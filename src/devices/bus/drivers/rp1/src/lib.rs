// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

//! Driver for the Raspberry Pi RP1 I/O controller, which the Raspberry Pi 5 has behind PCIe.
//!
//! RP1 is one PCI function with its peripherals (UART, SPI, I2C, GPIO, Ethernet, USB...) at fixed
//! offsets in BAR 1. The driver checks that it's an RP1 C0, then publishes each peripheral as a
//! platform device (VID RASPBERRYPI, PID RP1, DID per block, instance ID per instance), like the
//! platform bus does: a child node that serves `fuchsia.hardware.platform.device.Service`, and a
//! composite node spec `rp1-{name}` with a `pdev` parent, so that composite drivers with
//! `primary parent "pdev"` can bind.
//!
//! The driver binds to a composite that the board driver adds from the devicetree: RP1's PCI
//! function (`pci`) and the platform device of the devicetree's `rp1` node (`pdev`). The latter
//! has the metadata of the peripherals, which their platform devices forward (see `pdev_server`).
//!
//! A peripheral that uses RP1 clocks also gets a clock parent in its composite node spec for each,
//! from its `rp1.ClockReferences` metadata (see the board driver's `Rp1Visitor`): the node of the
//! clock driver with `fuchsia.BIND_ID` the node ID, with `fuchsia.NAME` the clock name, as the
//! SDK's clock visitor adds.
//!
//! The peripherals get their registers, interrupts (RP1's MSI-X vectors), RP1's BTI, metadata
//! and clocks: see `pdev_server`.

mod interrupts;
mod pdev_server;
mod peripherals;
mod registers;

use fdf_component::{
    Driver, DriverContext, DriverError, Node, NodeBuilder, ServiceOffer, driver_register,
};
use fidl::endpoints::ClientEnd;
use fidl_fuchsia_driver_framework::NodeControllerMarker;
use fidl_fuchsia_hardware_clockimpl as fclockimpl;
use fidl_fuchsia_hardware_pci as fpci;
use fidl_next_fuchsia_driver_framework as fdf_framework;
use fidl_next_fuchsia_hardware_platform_device as fpdev;
use fuchsia_async as fasync;
use fuchsia_component::server::ServiceFs;
use futures::StreamExt;
use log::{error, info};
use mmio::vmo::VmoMapping;
use pdev::PdevExt;
use std::sync::Arc;
use zx::Status;

use crate::interrupts::Interrupts;
use crate::pdev_server::{MmioSlice, PdevService, Resources, Rp1Resources, board_metadata_id};
use crate::peripherals::{PERIPHERALS, Peripheral};
use crate::registers::{
    IRQ_COUNT, PCIE_APBS_OFFSET, PCIE_APBS_SIZE, PcieApbsRegs, RP1_C0_CHIP_ID, SYSINFO_SIZE,
    SysinfoRegs,
};

/// The instance of the PCI parent in the composite.
const PCI_INSTANCE: &str = "pci";
/// The BAR with the peripherals.
const PERIPHERAL_BAR: u32 = 1;
/// The size of BAR 1. Linux refuses a smaller BAR 1 (it means that the firmware didn't set RP1 up).
const PERIPHERAL_BAR_SIZE: u64 = 0x40_0000;
/// The name of the platform device service in the outgoing directory and in the composite specs.
const PDEV_SERVICE: &str = "fuchsia.hardware.platform.device.Service";
/// The service of the clock driver's nodes.
const CLOCK_SERVICE: &str = "fuchsia.hardware.clock.Service";
/// The metadata with the clock references of a peripheral
/// (`Rp1Visitor::kClockReferencesMetadataId`).
const CLOCK_REFERENCES_METADATA: &str = "rp1.ClockReferences";

/// A clock that a peripheral uses: a node of the clock driver.
#[derive(Debug, PartialEq)]
struct ClockReference {
    /// The node ID in the clock controller's `ClockIdsMetadata`.
    node_id: u32,
    /// The `clock-names` entry, which is the name of the parent in the composite.
    name: Option<String>,
}

struct Rp1 {
    _node: Node,
    _children: Vec<ClientEnd<NodeControllerMarker>>,
    _scope: fasync::Scope,
}

driver_register!(Rp1);

impl Driver for Rp1 {
    const NAME: &str = "rp1";

    async fn start(mut context: DriverContext) -> Result<Self, DriverError> {
        let node = context.take_node()?;
        let pci = connect_pci(&context)?;
        let bar = peripheral_bar(&pci).await?;
        check_chip(&bar)?;
        let rp1 = Arc::new(rp1_resources(pci, &bar).await?);
        let board = context
            .connect_to_pdev()
            .inspect_err(|e| error!("Failed to connect to the board's platform device: {e}"))?;

        let composite_manager = context
            .incoming
            .connect_protocol_next::<fdf_framework::CompositeNodeManager>()
            .inspect_err(|e| error!("Failed to connect to CompositeNodeManager: {e}"))?
            .spawn();

        let scope = fasync::Scope::new_with_name(Self::NAME);
        let mut outgoing = ServiceFs::new();
        let mut children = Vec::with_capacity(PERIPHERALS.len());
        for peripheral in PERIPHERALS {
            let resources =
                Arc::new(Resources { peripheral, mmios: slice_regions(&bar, peripheral)? });
            let offer = ServiceOffer::<fpdev::Service>::new_next()
                .add_default_named_next(
                    &mut outgoing,
                    peripheral.name.to_string(),
                    PdevService {
                        resources,
                        board: board.clone(),
                        rp1: rp1.clone(),
                        scope: scope.to_handle(),
                    },
                )
                .build_zircon_offer_next();
            // The driver framework adds the `fuchsia.Service` property for the offered service.
            let args = NodeBuilder::new(peripheral.name)
                .add_property(
                    bind_fuchsia::BIND_PROTOCOL,
                    bind_fuchsia_platform::BIND_PROTOCOL_DEVICE,
                )
                .add_property(
                    bind_fuchsia::BIND_PLATFORM_DEV_VID,
                    bind_fuchsia_raspberrypi_platform::BIND_PLATFORM_DEV_VID_RASPBERRYPI,
                )
                .add_property(
                    bind_fuchsia::BIND_PLATFORM_DEV_PID,
                    bind_fuchsia_raspberrypi_platform::BIND_PLATFORM_DEV_PID_RP1,
                )
                .add_property(bind_fuchsia::BIND_PLATFORM_DEV_DID, peripheral.did)
                .add_property(bind_fuchsia::BIND_PLATFORM_DEV_INSTANCE_ID, peripheral.instance)
                .add_offer(offer)
                .build();
            let child = node
                .add_child(args)
                .await
                .inspect_err(|e| error!("Failed to add the node of {}: {e}", peripheral.name))?;
            children.push(child);

            let clocks = clock_references(&board, peripheral).await?;
            match composite_manager.add_spec_with(composite_spec(peripheral, &clocks)).await {
                Ok(Ok(_)) | Ok(Err(fdf_framework::CompositeNodeSpecError::AlreadyExists)) => {}
                Ok(Err(e)) => {
                    error!("Failed to add the composite node spec of {}: {e:?}", peripheral.name);
                    return Err(Status::INTERNAL.into());
                }
                Err(e) => {
                    error!("Failed to add the composite node spec of {}: {e}", peripheral.name);
                    return Err(Status::INTERNAL.into());
                }
            }
        }

        context.serve_outgoing(&mut outgoing)?;
        scope.spawn(outgoing.collect());

        info!("Published {} RP1 peripherals", PERIPHERALS.len());
        Ok(Self { _node: node, _children: children, _scope: scope })
    }

    async fn stop(self) {}
}

fn connect_pci(context: &DriverContext) -> Result<fpci::DeviceProxy, DriverError> {
    Ok(context
        .incoming
        .service::<fpci::ServiceProxy>()
        .instance(PCI_INSTANCE)
        .connect()
        .inspect_err(|e| error!("Failed to connect to the PCI service: {e}"))?
        .connect_to_device()
        .map_err(|e| {
            error!("Failed to connect to the PCI device: {e:?}");
            Status::NOT_FOUND
        })?)
}

/// Converts the result of a PCI call.
fn pci_result<T>(result: Result<Result<T, i32>, fidl::Error>, what: &str) -> Result<T, Status> {
    match result {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(raw)) => {
            let status = Status::err_from_raw(raw);
            error!("Failed to {what}: {status}");
            Err(status)
        }
        Err(e) => {
            error!("Failed to {what}: {e}");
            Err(Status::INTERNAL)
        }
    }
}

/// Sets up what the peripherals share: enables bus mastering and the MSI-X vectors, and gets the
/// BTI (`rp1_probe`).
async fn rp1_resources(pci: fpci::DeviceProxy, bar: &zx::Vmo) -> Result<Rp1Resources, DriverError> {
    pci_result(pci.set_bus_mastering(true).await, "enable bus mastering")?;
    pci_result(
        pci.set_interrupt_mode(fpci::InterruptMode::MsiX, IRQ_COUNT).await,
        "enable the MSI-X vectors",
    )?;
    let bti = pci_result(pci.get_bti(0).await, "get the BTI")?;
    let apbs = VmoMapping::map(
        usize::try_from(PCIE_APBS_OFFSET).map_err(|_| Status::OUT_OF_RANGE)?,
        PCIE_APBS_SIZE,
        bar.duplicate_handle(zx::Rights::SAME_RIGHTS)?,
    )
    .inspect_err(|e| error!("Failed to map the PCIe APB registers: {e}"))?;
    Ok(Rp1Resources { interrupts: Interrupts::new(pci, PcieApbsRegs::new(apbs)), bti })
}

/// Returns the VMO of BAR 1.
async fn peripheral_bar(pci: &fpci::DeviceProxy) -> Result<zx::Vmo, DriverError> {
    let bar = pci
        .get_bar(PERIPHERAL_BAR)
        .await
        .map_err(|e| {
            error!("Failed to get BAR {PERIPHERAL_BAR}: {e:?}");
            Status::INTERNAL
        })?
        .map_err(|raw| {
            let status = Status::err_from_raw(raw);
            error!("Failed to get BAR {PERIPHERAL_BAR}: {status}");
            status
        })?;
    let fpci::BarResult::Vmo(vmo) = bar.result else {
        error!("BAR {PERIPHERAL_BAR} isn't a memory BAR");
        return Err(Status::WRONG_TYPE.into());
    };
    if bar.size < PERIPHERAL_BAR_SIZE {
        error!(
            "BAR {PERIPHERAL_BAR} is {:#x} bytes instead of {PERIPHERAL_BAR_SIZE:#x}: is the \
             firmware running?",
            bar.size
        );
        return Err(Status::NOT_SUPPORTED.into());
    }
    Ok(vmo)
}

/// Fails unless the chip is an RP1 C0, the only one that the peripheral table is for.
fn check_chip(bar: &zx::Vmo) -> Result<(), DriverError> {
    let vmo = bar.duplicate_handle(zx::Rights::SAME_RIGHTS)?;
    let sysinfo = SysinfoRegs::new(
        VmoMapping::map(0, SYSINFO_SIZE, vmo)
            .inspect_err(|e| error!("Failed to map the sysinfo registers: {e}"))?,
    );
    let chip_id = sysinfo.chip_id().read().0;
    let platform = sysinfo.platform().read();
    if chip_id != RP1_C0_CHIP_ID {
        error!("Unsupported RP1 chip ID {chip_id:#010x}, expected {RP1_C0_CHIP_ID:#010x}");
        return Err(Status::NOT_SUPPORTED.into());
    }
    info!(
        "Found RP1 C0 (chip ID {chip_id:#010x}, ASIC {}, FPGA {})",
        platform.asic(),
        platform.fpga()
    );
    Ok(())
}

/// Returns the register regions of `peripheral` as slices of `bar`.
fn slice_regions(bar: &zx::Vmo, peripheral: &Peripheral) -> Result<Vec<MmioSlice>, DriverError> {
    let page_size = u64::from(zx::system_get_page_size());
    peripheral
        .regions
        .iter()
        .map(|region| {
            let vmo = bar
                .create_child(
                    zx::VmoChildOptions::SLICE,
                    region.offset,
                    region.size.next_multiple_of(page_size),
                )
                .inspect_err(|e| {
                    error!("Failed to slice {} {} out of BAR 1: {e}", peripheral.name, region.name)
                })?;
            Ok(MmioSlice { vmo, size: region.size })
        })
        .collect()
}

/// Returns the clock references of `peripheral` from the board's metadata, if it has any.
async fn clock_references(
    board: &fidl_next::Client<fpdev::Device>,
    peripheral: &Peripheral,
) -> Result<Vec<ClockReference>, DriverError> {
    let Some(id) = board_metadata_id(peripheral, CLOCK_REFERENCES_METADATA) else {
        return Ok(Vec::new());
    };
    let bytes = match board.get_metadata(id.as_str()).await {
        Ok(Ok(response)) => response.metadata,
        Ok(Err(Status::NOT_FOUND)) => return Ok(Vec::new()),
        Ok(Err(status)) => {
            error!("Failed to get the clock references of {}: {status}", peripheral.name);
            return Err(status.into());
        }
        Err(e) => {
            error!("Failed to get the clock references of {}: {e}", peripheral.name);
            return Err(Status::INTERNAL.into());
        }
    };
    decode_clock_references(&bytes).inspect_err(|e| {
        error!("Invalid clock references of {}: {e}", peripheral.name);
    })
}

fn decode_clock_references(bytes: &[u8]) -> Result<Vec<ClockReference>, DriverError> {
    let metadata: fclockimpl::ClockIdsMetadata =
        fidl::unpersist(bytes).map_err(|_| Status::INVALID_ARGS)?;
    metadata
        .clock_nodes
        .unwrap_or_default()
        .into_iter()
        .map(|node| {
            let node_id = node.node_id.ok_or(Status::INVALID_ARGS)?;
            Ok(ClockReference { node_id, name: node.name })
        })
        .collect()
}

/// Returns the composite node spec of `peripheral`, with the `pdev` parent that the platform bus
/// would add (see `PlatformBus::AddCompositeNodeSpec`), and the parents of its `clocks`.
fn composite_spec(
    peripheral: &Peripheral,
    clocks: &[ClockReference],
) -> fdf_framework::CompositeNodeSpec {
    let int = fdf_framework::NodePropertyValue::IntValue;
    let ids = [
        (bind_fuchsia::BIND_PROTOCOL, bind_fuchsia_platform::BIND_PROTOCOL_DEVICE),
        (
            bind_fuchsia::BIND_PLATFORM_DEV_VID,
            bind_fuchsia_raspberrypi_platform::BIND_PLATFORM_DEV_VID_RASPBERRYPI,
        ),
        (
            bind_fuchsia::BIND_PLATFORM_DEV_PID,
            bind_fuchsia_raspberrypi_platform::BIND_PLATFORM_DEV_PID_RP1,
        ),
        (bind_fuchsia::BIND_PLATFORM_DEV_DID, peripheral.did),
        (bind_fuchsia::BIND_PLATFORM_DEV_INSTANCE_ID, peripheral.instance),
    ];
    let bind_rules = ids
        .iter()
        .map(|&(key, value)| fdf_framework::BindRule2 {
            key: key.to_string(),
            condition: fdf_framework::Condition::Accept,
            values: vec![int(value)],
        })
        .collect();
    let mut properties: Vec<_> = ids
        .iter()
        .map(|&(key, value)| fdf_framework::NodeProperty2 {
            key: key.to_string(),
            value: int(value),
        })
        .collect();
    properties.push(fdf_framework::NodeProperty2 {
        key: bind_fuchsia::SERVICE.to_string(),
        value: fdf_framework::NodePropertyValue::StringValue(PDEV_SERVICE.to_string()),
    });
    let mut parents = vec![fdf_framework::ParentSpec2 { bind_rules, properties }];
    parents.extend(clocks.iter().map(clock_reference_spec));
    fdf_framework::CompositeNodeSpec {
        name: Some(format!("rp1-{}", peripheral.name)),
        parents2: Some(parents),
        ..Default::default()
    }
}

/// The parent of a clock, as the SDK's clock visitor adds (`ClockImplVisitor::AddChildNodeSpec`).
fn clock_reference_spec(clock: &ClockReference) -> fdf_framework::ParentSpec2 {
    let service = fdf_framework::NodePropertyValue::StringValue(CLOCK_SERVICE.to_string());
    let bind_rules = vec![
        fdf_framework::BindRule2 {
            key: bind_fuchsia::SERVICE.to_string(),
            condition: fdf_framework::Condition::Accept,
            values: vec![service.clone()],
        },
        fdf_framework::BindRule2 {
            key: bind_fuchsia::ID.to_string(),
            condition: fdf_framework::Condition::Accept,
            values: vec![fdf_framework::NodePropertyValue::IntValue(clock.node_id)],
        },
    ];
    let mut properties = vec![fdf_framework::NodeProperty2 {
        key: bind_fuchsia::SERVICE.to_string(),
        value: service,
    }];
    if let Some(name) = &clock.name {
        properties.push(fdf_framework::NodeProperty2 {
            key: bind_fuchsia::NAME.to_string(),
            value: fdf_framework::NodePropertyValue::StringValue(name.clone()),
        });
    }
    fdf_framework::ParentSpec2 { bind_rules, properties }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn int_values(rules: &[fdf_framework::BindRule2], key: &str) -> Vec<u32> {
        rules
            .iter()
            .filter(|rule| rule.key == key)
            .flat_map(|rule| &rule.values)
            .map(|value| match value {
                fdf_framework::NodePropertyValue::IntValue(v) => *v,
                other => panic!("{key} isn't an int: {other:?}"),
            })
            .collect()
    }

    #[fuchsia::test]
    fn composite_spec_matches_the_child() {
        let uart = PERIPHERALS.iter().find(|p| p.name == "uart2").unwrap();
        let spec = composite_spec(uart, &[]);
        assert_eq!(spec.name.as_deref(), Some("rp1-uart2"));
        let parents = spec.parents2.unwrap();
        assert_eq!(parents.len(), 1);
        let rules = &parents[0].bind_rules;
        assert_eq!(
            int_values(rules, bind_fuchsia::BIND_PLATFORM_DEV_DID),
            [bind_fuchsia_raspberrypi_platform::BIND_PLATFORM_DEV_DID_RP1_UART]
        );
        assert_eq!(int_values(rules, bind_fuchsia::BIND_PLATFORM_DEV_INSTANCE_ID), [2]);
        assert!(parents[0].properties.iter().any(|p| p.key == bind_fuchsia::SERVICE
            && p.value == fdf_framework::NodePropertyValue::StringValue(PDEV_SERVICE.to_string())));
    }

    #[fuchsia::test]
    fn composite_spec_has_the_clocks() {
        let ethernet = PERIPHERALS.iter().find(|p| p.name == "ethernet").unwrap();
        let clocks = [
            ClockReference { node_id: 1, name: Some("pclk".to_string()) },
            ClockReference { node_id: 4, name: None },
        ];
        let parents = composite_spec(ethernet, &clocks).parents2.unwrap();
        assert_eq!(parents.len(), 3);

        let pclk = &parents[1];
        assert_eq!(int_values(&pclk.bind_rules, bind_fuchsia::ID), [1]);
        let service = fdf_framework::NodePropertyValue::StringValue(CLOCK_SERVICE.to_string());
        assert!(
            pclk.bind_rules
                .iter()
                .any(|rule| rule.key == bind_fuchsia::SERVICE && rule.values == [service.clone()])
        );
        assert!(pclk.properties.iter().any(|p| p.key == bind_fuchsia::NAME
            && p.value == fdf_framework::NodePropertyValue::StringValue("pclk".to_string())));

        let unnamed = &parents[2];
        assert_eq!(int_values(&unnamed.bind_rules, bind_fuchsia::ID), [4]);
        assert!(!unnamed.properties.iter().any(|p| p.key == bind_fuchsia::NAME));
    }

    #[fuchsia::test]
    fn decodes_clock_references() {
        let metadata = fclockimpl::ClockIdsMetadata {
            clock_nodes: Some(vec![fclockimpl::ClockNodeDescriptor {
                node_id: Some(3),
                clock_id: Some(29),
                name: Some("tsu_clk".to_string()),
                ..Default::default()
            }]),
            ..Default::default()
        };
        let bytes = fidl::persist(&metadata).unwrap();
        assert_eq!(
            decode_clock_references(&bytes).unwrap(),
            [ClockReference { node_id: 3, name: Some("tsu_clk".to_string()) }]
        );

        let metadata = fclockimpl::ClockIdsMetadata {
            clock_nodes: Some(vec![fclockimpl::ClockNodeDescriptor::default()]),
            ..Default::default()
        };
        assert!(decode_clock_references(&fidl::persist(&metadata).unwrap()).is_err());
        assert!(decode_clock_references(&[1, 2, 3]).is_err());
    }

    #[fuchsia::test]
    fn slices_are_page_rounded() {
        let bar = zx::Vmo::create(PERIPHERAL_BAR_SIZE).unwrap();
        let gpio = PERIPHERALS.iter().find(|p| p.name == "gpio").unwrap();
        let slices = slice_regions(&bar, gpio).unwrap();
        assert_eq!(slices.len(), 3);
        assert_eq!(slices[0].size, 0xc000);

        let uart = PERIPHERALS.iter().find(|p| p.name == "uart0").unwrap();
        let slices = slice_regions(&bar, uart).unwrap();
        assert_eq!(slices[0].size, 0x100);
        assert_eq!(slices[0].vmo.get_size().unwrap(), u64::from(zx::system_get_page_size()));
    }

    #[fuchsia::test]
    fn check_chip_accepts_c0_only() {
        let bar = zx::Vmo::create(PERIPHERAL_BAR_SIZE).unwrap();
        bar.write(&RP1_C0_CHIP_ID.to_le_bytes(), 0).unwrap();
        assert!(check_chip(&bar).is_ok());

        // RP1_B0_CHIP_ID.
        bar.write(&0x1000_1927u32.to_le_bytes(), 0).unwrap();
        assert!(check_chip(&bar).is_err());
    }
}
