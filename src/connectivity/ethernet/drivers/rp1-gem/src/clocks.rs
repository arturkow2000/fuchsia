// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

//! The controller's clocks, from the composite's clock parents (named after `clock-names`), as
//! Linux's `macb_clk_init` gets them.

use fdf_component::{DriverContext, DriverError, ServiceInstance};
use fidl_next::{Client, ProtocolError};
use fidl_next_fuchsia_hardware_clock as fclock;
use log::{debug, error, warn};
use zx::Status;

/// The clocks in the order Linux enables them, and whether the controller can do without them.
/// RP1 has no `rx_clk`: in RGMII mode the PHY gives the receive clock.
const CLOCKS: [(&str, bool); 4] = [
    // The APB clock of the registers, which MDC is divided from.
    ("pclk", false),
    // The AHB clock of the DMA.
    ("hclk", false),
    // The transmit clock (125 MHz for gigabit RGMII).
    ("tx_clk", true),
    // The timestamp unit clock.
    ("tsu_clk", true),
];

fn connect(context: &DriverContext, name: &str) -> Result<Client<fclock::Clock>, DriverError> {
    let service = context
        .incoming
        .service::<ServiceInstance<fclock::Service>>()
        .instance(name)
        .connect_next()?;
    let (client, server) = fidl_next::fuchsia::create_channel();
    service.clock(server)?;
    Ok(client.spawn())
}

/// The enabled clocks.
pub struct Clocks {
    /// In the order they were enabled.
    enabled: Vec<(&'static str, Client<fclock::Clock>)>,
}

impl Clocks {
    /// Enables the clocks. On failure, disables the ones it enabled.
    pub async fn enable(context: &DriverContext) -> Result<Self, DriverError> {
        let mut clocks = Clocks { enabled: Vec::with_capacity(CLOCKS.len()) };
        for (name, optional) in CLOCKS {
            let clock = match connect(context, name) {
                Ok(clock) => clock,
                Err(e) if optional => {
                    debug!("No {name}: {e}");
                    continue;
                }
                Err(e) => {
                    error!("Failed to connect to {name}: {e}");
                    clocks.disable().await;
                    return Err(e);
                }
            };
            let status = match clock.enable().await {
                Ok(Ok(_)) => {
                    clocks.enabled.push((name, clock));
                    continue;
                }
                // The composite has no such parent.
                Err(fidl_next::Error::Protocol(ProtocolError::PeerClosed)) if optional => {
                    debug!("No {name}");
                    continue;
                }
                Ok(Err(status)) => status,
                Err(e) => {
                    error!("Failed to enable {name}: {e}");
                    Status::INTERNAL
                }
            };
            error!("Failed to enable {name}: {status}");
            clocks.disable().await;
            return Err(status.into());
        }
        Ok(clocks)
    }

    /// The rate of `pclk`.
    pub async fn pclk_hz(&self) -> Result<u64, Status> {
        let (_, pclk) = self.enabled.first().ok_or(Status::BAD_STATE)?;
        match pclk.get_rate().await {
            Ok(Ok(response)) => Ok(response.hz),
            Ok(Err(status)) => Err(status),
            Err(e) => {
                error!("Failed to get the rate of pclk: {e}");
                Err(Status::INTERNAL)
            }
        }
    }

    /// Disables the clocks, in the reverse order (`macb_clks_disable` uses a bulk disable).
    pub async fn disable(&mut self) {
        while let Some((name, clock)) = self.enabled.pop() {
            match clock.disable().await {
                Ok(Ok(_)) => {}
                Ok(Err(status)) => warn!("Failed to disable {name}: {status}"),
                Err(e) => warn!("Failed to disable {name}: {e}"),
            }
        }
    }
}
