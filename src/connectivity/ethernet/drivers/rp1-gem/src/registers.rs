// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

//! Registers of the Cadence GEM Ethernet controller in RP1, from Linux's
//! `drivers/net/ethernet/cadence/macb.h`, and of its DMA descriptors. Only what this driver uses is
//! defined.

use mmio::{register, register_block};

/// The size in bytes of the controller's registers (the `reg` of `ethernet@100000` in the
/// devicetree).
pub const CONTROLLER_SIZE: usize = 0x4000;

/// `MID.IDNUM` of a GEM. Lower values are the older MACB (`macb_is_gem`).
pub const GEM_IDNUM_MIN: u16 = 0x2;

/// The most queues a GEM has (`MACB_MAX_QUEUES`). Queue 0 has its registers in the main block, the
/// others in the indexed `Queue*` registers, where index `q - 1` is queue `q`.
pub const MAX_QUEUES: usize = 8;

register_block! {
    pub struct GemRegs<M> {
        pub ncr: Ncr,
        pub ncfgr: Ncfgr,
        pub nsr: Nsr,
        pub usrio: Usrio,
        pub dmacfg: Dmacfg,
        pub tsr: Tsr,
        pub rbqp: Rbqp,
        pub tbqp: Tbqp,
        pub rsr: Rsr,
        pub isr: Isr,
        pub ier: Ier,
        pub idr: Idr,
        pub imr: Imr,
        pub man: Man,
        pub pbufrxcut: Pbufrxcut,
        pub jml: Jml,
        pub amp: Amp,
        pub intmod: Intmod,
        pub hrb: Hrb,
        pub hrt: Hrt,
        pub sa1b: Sa1b,
        pub sa1t: Sa1t,
        pub mid: Mid,
        pub dcfg1: Dcfg1,
        pub dcfg6: Dcfg6,
        pub queue_isr: QueueIsr,
        pub queue_tbqp: QueueTbqp,
        pub queue_rbqp: QueueRbqp,
        pub tbqph: Tbqph,
        pub rbqph: Rbqph,
        pub queue_ier: QueueIer,
        pub queue_idr: QueueIdr,
    }
}

register! {
    #[register(offset = 0x0, mode = RW)]
    /// Network control (`GEM_NCR`).
    pub struct Ncr(u32) {
        /// Local loopback (`LLB`).
        pub bool, llb, set_llb: 1;
        /// Receive enable (`RE`).
        pub bool, re, set_re: 2;
        /// Transmit enable (`TE`).
        pub bool, te, set_te: 3;
        /// Management port (MDIO) enable (`MPE`).
        pub bool, mpe, set_mpe: 4;
        /// Clear the statistics registers (`CLRSTAT`).
        pub bool, clrstat, set_clrstat: 5;
        /// Start transmission (`TSTART`).
        pub bool, tstart, set_tstart: 9;
        /// Halt transmission (`THALT`).
        pub bool, thalt, set_thalt: 10;
    }

    #[register(offset = 0x4, mode = RW)]
    /// Network configuration (`GEM_NCFGR`).
    pub struct Ncfgr(u32) {
        /// 100 Mbit/s rather than 10 Mbit/s (`SPD`).
        pub bool, spd, set_spd: 0;
        /// Full duplex (`FD`).
        pub bool, fd, set_fd: 1;
        /// Receive frames of up to `JML` bytes (`JFRAME`).
        pub bool, jframe, set_jframe: 3;
        /// Copy all frames: promiscuous mode (`CAF`).
        pub bool, caf, set_caf: 4;
        /// Don't receive broadcast frames (`NBC`).
        pub bool, nbc, set_nbc: 5;
        /// Receive multicast frames whose address hashes to a bit set in `HRB` and `HRT`
        /// (`MACB_NCFGR_MTI`).
        pub bool, mtihen, set_mtihen: 6;
        /// Gigabit mode (`GBE`).
        pub bool, gbe, set_gbe: 10;
        /// Pause enable (`PAE`).
        pub bool, pae, set_pae: 13;
        /// How many bytes the controller skips at the start of a receive buffer (`RBOF`).
        pub u8, rbof, set_rbof: 15, 14;
        /// Remove the FCS of received frames (`DRFCS`).
        pub bool, drfcs, set_drfcs: 17;
        /// The divider of the MDC clock from `pclk`; see [`MdcDiv`] (`GEM_CLK`).
        pub u8, from into MdcDiv, mdc_div, set_mdc_div: 20, 18;
        /// The width of the data bus; see [`Dbw`] (`GEM_DBW`).
        pub u8, from into Dbw, dbw, set_dbw: 22, 21;
        /// Receive checksum offload (`RXCOEN`).
        pub bool, rxcoen, set_rxcoen: 24;
    }

    #[register(offset = 0x8, mode = RO)]
    /// Network status (`MACB_NSR`).
    pub struct Nsr(u32) {
        /// The state of the MDIO pin (`MDIO`).
        pub bool, mdio, _: 1;
        /// The PHY management logic is idle (`IDLE`).
        pub bool, idle, _: 2;
    }

    #[register(offset = 0xc, mode = RW)]
    /// User I/O: the PHY interface (`GEM_USRIO`).
    pub struct Usrio(u32) {
        /// RGMII rather than GMII or MII (`GEM_RGMII`).
        pub bool, rgmii, set_rgmii: 0;
    }

    #[register(offset = 0x10, mode = RW)]
    /// DMA configuration (`GEM_DMACFG`).
    pub struct Dmacfg(u32) {
        /// The length of fixed bursts on the AHB/AXI bus, in beats (`GEM_FBLDO`).
        pub u8, fbldo, set_fbldo: 4, 0;
        /// Descriptors are big endian (`GEM_ENDIA_DESC`).
        pub bool, endia_desc, set_endia_desc: 6;
        /// Packet data is big endian (`GEM_ENDIA_PKT`).
        pub bool, endia_pkt, set_endia_pkt: 7;
        /// The size of the receive packet buffer memory, all of it when 3 (`GEM_RXBMS`).
        pub u8, rxbms, set_rxbms: 9, 8;
        /// Use all of the transmit packet buffer memory (`GEM_TXPBMS`).
        pub bool, txpbms, set_txpbms: 10;
        /// Transmit checksum offload (`GEM_TXCOEN`).
        pub bool, txcoen, set_txcoen: 11;
        /// The size of a receive buffer of queue 0, in [`RX_BUFFER_MULTIPLE`] bytes (`GEM_RXBS`).
        pub u8, rxbs, set_rxbs: 23, 16;
        /// Receive descriptors have timestamps (`GEM_RXEXT`).
        pub bool, rxext, set_rxext: 28;
        /// Transmit descriptors have timestamps (`GEM_TXEXT`).
        pub bool, txext, set_txext: 29;
        /// 64 bit descriptors and addresses (`GEM_ADDR64`).
        pub bool, addr64, set_addr64: 30;
    }

    #[register(offset = 0x14, mode = RW)]
    /// Transmit status. Writing a bit clears it (`MACB_TSR`).
    pub struct Tsr(u32) {
        /// A used descriptor was read (`MACB_UBR`).
        pub bool, ubr, _: 0;
        /// The retry limit was exceeded (`MACB_TSR_RLE`).
        pub bool, rle, _: 2;
        /// Transmitting (`MACB_TGO`).
        pub bool, tgo, _: 3;
        /// A frame was corrupted by a bus error (`MACB_BEX`).
        pub bool, bex, _: 4;
        /// A frame was transmitted (`MACB_COMP`).
        pub bool, comp, _: 5;
        /// Transmit underrun (`MACB_UND`).
        pub bool, und, _: 6;
    }

    #[register(offset = 0x18, mode = RW)]
    /// The low 32 bits of the address of queue 0's receive descriptors, then the one the controller
    /// is at (`MACB_RBQP`).
    pub struct Rbqp(u32) {
        pub u32, addr, set_addr: 31, 0;
    }

    #[register(offset = 0x1c, mode = RW)]
    /// The low 32 bits of the address of queue 0's transmit descriptors, then the one the
    /// controller is at (`MACB_TBQP`).
    pub struct Tbqp(u32) {
        pub u32, addr, set_addr: 31, 0;
    }

    #[register(offset = 0x20, mode = RW)]
    /// Receive status. Writing a bit clears it (`MACB_RSR`).
    pub struct Rsr(u32) {
        /// No receive buffer was available (`MACB_BNA`).
        pub bool, bna, _: 0;
        /// A frame was received (`MACB_REC`).
        pub bool, rec, _: 1;
        /// Receive overrun (`MACB_OVR`).
        pub bool, ovr, _: 2;
    }

    #[register(offset = 0x24, mode = RW)]
    /// Queue 0's interrupt status. Reading clears it, or writing a bit does if `DCFG1.IRQCOR` is
    /// clear (`MACB_ISR`).
    pub struct Isr(u32) {
        pub u32, from into Irqs, irqs, set_irqs: 31, 0;
    }

    #[register(offset = 0x28, mode = WO)]
    /// Enables queue 0's interrupts written (`MACB_IER`).
    pub struct Ier(u32) {
        pub u32, from into Irqs, _, set_irqs: 31, 0;
    }

    #[register(offset = 0x2c, mode = WO)]
    /// Disables queue 0's interrupts written (`MACB_IDR`).
    pub struct Idr(u32) {
        pub u32, from into Irqs, _, set_irqs: 31, 0;
    }

    #[register(offset = 0x30, mode = RO)]
    /// Queue 0's disabled interrupts (`MACB_IMR`).
    pub struct Imr(u32) {
        pub u32, from into Irqs, irqs, _: 31, 0;
    }

    #[register(offset = 0x34, mode = RW)]
    /// PHY maintenance: writing it starts an MDIO frame (`MACB_MAN`).
    pub struct Man(u32) {
        /// The data to write, or that was read (`DATA`).
        pub u16, data, set_data: 15, 0;
        /// Must be [`MAN_CODE`] (`CODE`).
        pub u8, code, set_code: 17, 16;
        /// The PHY register (`REGA`).
        pub u8, rega, set_rega: 22, 18;
        /// The PHY address (`PHYA`).
        pub u8, phya, set_phya: 27, 23;
        /// The operation: [`MAN_READ`] or [`MAN_WRITE`] (`RW`).
        pub u8, rw, set_rw: 29, 28;
        /// Start of frame: [`MAN_SOF_C22`] for clause 22 (`SOF`).
        pub u8, sof, set_sof: 31, 30;
    }

    #[register(offset = 0x44, mode = RW)]
    /// Receive partial store and forward (`GEM_PBUFRXCUT`).
    pub struct Pbufrxcut(u32) {
        /// The watermark, in units of the bus width (`GEM_WTRMRK`).
        pub u16, watermark, set_watermark: 15, 0;
        /// Enable partial store and forward (`GEM_ENCUTTHRU`).
        pub bool, encutthru, set_encutthru: 31;
    }

    #[register(offset = 0x48, mode = RW)]
    /// The longest frame received with `NCFGR.JFRAME` (`GEM_JML`).
    pub struct Jml(u32) {
        pub u16, length, set_length: 13, 0;
    }

    #[register(offset = 0x54, mode = RW)]
    /// AXI pipelining (`GEM_AMP`).
    pub struct Amp(u32) {
        /// The most outstanding AXI reads (`GEM_AR2R_MAX_PIPE`).
        pub u8, ar2r_max_pipe, set_ar2r_max_pipe: 7, 0;
        /// The most outstanding AXI writes (`GEM_AW2W_MAX_PIPE`).
        pub u8, aw2w_max_pipe, set_aw2w_max_pipe: 15, 8;
        /// Count outstanding writes from the AW to the B channel, not to the W channel
        /// (`GEM_AW2B_FILL`).
        pub bool, aw2b_fill, set_aw2b_fill: 16;
    }

    #[register(offset = 0x5c, mode = RW)]
    /// Interrupt moderation, in units of 800 ns (`GEM_INTMOD`).
    pub struct Intmod(u32) {
        pub u8, rx, set_rx: 7, 0;
        pub u8, tx, set_tx: 23, 16;
    }

    #[register(offset = 0x80, mode = RW)]
    /// Hash buckets 0 to 31 of the multicast filter (`GEM_HRB`).
    pub struct Hrb(u32) {
        pub u32, buckets, set_buckets: 31, 0;
    }

    #[register(offset = 0x84, mode = RW)]
    /// Hash buckets 32 to 63 of the multicast filter (`GEM_HRT`).
    pub struct Hrt(u32) {
        pub u32, buckets, set_buckets: 31, 0;
    }

    #[register(offset = 0x88, mode = RW)]
    /// The bottom 4 bytes of specific address 1, the MAC address (`GEM_SA1B`).
    pub struct Sa1b(u32) {
        pub u32, addr, set_addr: 31, 0;
    }

    #[register(offset = 0x8c, mode = RW)]
    /// The top 2 bytes of specific address 1, the MAC address (`GEM_SA1T`).
    pub struct Sa1t(u32) {
        pub u16, addr, set_addr: 15, 0;
    }

    #[register(offset = 0xfc, mode = RO)]
    /// Module ID (`MACB_MID`).
    pub struct Mid(u32) {
        /// The module: at least [`GEM_IDNUM_MIN`] for a GEM (`IDNUM`).
        pub u16, idnum, _: 27, 16;
        /// The revision (`REV`).
        pub u16, rev, _: 15, 0;
    }
}

register! {
    #[register(offset = 0x280, mode = RO)]
    /// Design configuration 1 (`GEM_DCFG1`).
    pub struct Dcfg1(u32) {
        /// Reading `ISR` clears it; otherwise writing does (`GEM_IRQCOR`).
        pub bool, irqcor, _: 23;
        /// The width of the data bus: [`DBWDEF_64`] or [`DBWDEF_128`], else 32 bits
        /// (`GEM_DBWDEF`).
        pub u8, dbwdef, _: 27, 25;
    }

    #[register(offset = 0x294, mode = RO)]
    /// Design configuration 6 (`GEM_DCFG6`).
    pub struct Dcfg6(u32) {
        /// The queues there are, bit `q` for queue `q`; queue 0 always is.
        pub u8, queues, _: 7, 0;
        /// 64 bit addressing (`GEM_DAW64`).
        pub bool, daw64, _: 23;
    }

    #[indexed_register(offset = 0x400, stride = 4, count = 7, mode = RW)]
    /// Like [`Isr`], of queue `index + 1` (`GEM_ISR`).
    pub struct QueueIsr(u32) {
        pub u32, from into Irqs, irqs, set_irqs: 31, 0;
    }

    #[indexed_register(offset = 0x440, stride = 4, count = 7, mode = RW)]
    /// Like [`Tbqp`], of queue `index + 1` (`GEM_TBQP`).
    pub struct QueueTbqp(u32) {
        pub u32, addr, set_addr: 31, 0;
    }

    #[indexed_register(offset = 0x480, stride = 4, count = 7, mode = RW)]
    /// Like [`Rbqp`], of queue `index + 1` (`GEM_RBQP`).
    pub struct QueueRbqp(u32) {
        pub u32, addr, set_addr: 31, 0;
    }

    #[register(offset = 0x4c8, mode = RW)]
    /// The high 32 bits of the address of every queue's transmit descriptors (`GEM_TBQPH`).
    pub struct Tbqph(u32) {
        pub u32, addr, set_addr: 31, 0;
    }

    #[register(offset = 0x4d4, mode = RW)]
    /// The high 32 bits of the address of every queue's receive descriptors (`GEM_RBQPH`).
    pub struct Rbqph(u32) {
        pub u32, addr, set_addr: 31, 0;
    }

    #[indexed_register(offset = 0x600, stride = 4, count = 7, mode = WO)]
    /// Like [`Ier`], of queue `index + 1` (`GEM_IER`).
    pub struct QueueIer(u32) {
        pub u32, from into Irqs, _, set_irqs: 31, 0;
    }

    #[indexed_register(offset = 0x620, stride = 4, count = 7, mode = WO)]
    /// Like [`Idr`], of queue `index + 1` (`GEM_IDR`).
    pub struct QueueIdr(u32) {
        pub u32, from into Irqs, _, set_irqs: 31, 0;
    }
}

/// `DCFG1.DBWDEF` of a 64 bit data bus.
pub const DBWDEF_64: u8 = 2;
/// `DCFG1.DBWDEF` of a 128 bit data bus.
pub const DBWDEF_128: u8 = 4;

/// The unit of `DMACFG.RXBS` (`RX_BUFFER_MULTIPLE`).
pub const RX_BUFFER_MULTIPLE: usize = 64;

bitfield::bitfield! {
    /// The interrupts of a queue, as in `ISR`, `IER`, `IDR` and `IMR` (`MACB_*` bits).
    #[derive(Copy, Clone, PartialEq, Eq, Default)]
    pub struct Irqs(pub u32);
    impl Debug;
    /// A frame was received (`MACB_RCOMP`).
    pub bool, rcomp, set_rcomp: 1;
    /// A used receive descriptor was read (`MACB_RXUBR`).
    pub bool, rxubr, set_rxubr: 2;
    /// A used transmit descriptor was read: the controller caught up (`MACB_TXUBR`).
    pub bool, txubr, set_txubr: 3;
    /// Transmit underrun (`MACB_ISR_TUND`).
    pub bool, tund, set_tund: 4;
    /// The retry limit was exceeded (`MACB_ISR_RLE`).
    pub bool, rle, set_rle: 5;
    /// A frame was corrupted by a bus error (`MACB_TXERR`).
    pub bool, txerr, set_txerr: 6;
    /// A frame was transmitted (`MACB_TCOMP`).
    pub bool, tcomp, set_tcomp: 7;
    /// Receive overrun (`MACB_ISR_ROVR`).
    pub bool, rovr, set_rovr: 10;
    /// A DMA bus error (`MACB_HRESP`).
    pub bool, hresp, set_hresp: 11;
}

impl Irqs {
    /// Every interrupt, as Linux's `-1`.
    pub const ALL: Self = Self(u32::MAX);

    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// The receive interrupts this driver uses (`MACB_RX_INT_FLAGS`).
    pub fn rx() -> Self {
        let mut irqs = Self::default();
        irqs.set_rcomp(true);
        irqs.set_rovr(true);
        irqs
    }

    /// The transmit errors (`MACB_TX_ERR_FLAGS`).
    pub fn tx_err() -> Self {
        let mut irqs = Self::default();
        irqs.set_tund(true);
        irqs.set_rle(true);
        irqs.set_txerr(true);
        irqs
    }

    /// The transmit interrupts this driver uses (`MACB_TX_INT_FLAGS`).
    pub fn tx() -> Self {
        let mut irqs = Self::tx_err();
        irqs.set_tcomp(true);
        irqs.set_txubr(true);
        irqs
    }

    /// What the driver enables when the link is up: [`Self::rx`], [`Self::tx`] and `HRESP`.
    pub fn enabled() -> Self {
        let mut irqs = Self(Self::rx().0 | Self::tx().0);
        irqs.set_hresp(true);
        irqs
    }

    pub fn intersects(&self, other: Self) -> bool {
        self.0 & other.0 != 0
    }
}

impl From<u32> for Irqs {
    fn from(value: u32) -> Self {
        Self(value)
    }
}

impl From<Irqs> for u32 {
    fn from(value: Irqs) -> Self {
        value.0
    }
}

impl Tsr {
    /// Every status bit, to clear them, as Linux's `-1`.
    pub const ALL: Self = Self(u32::MAX);
}

impl Rsr {
    /// Every status bit, to clear them, as Linux's `-1`.
    pub const ALL: Self = Self(u32::MAX);
}

/// The width of the data bus (`GEM_DBW*`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Dbw {
    Dbw32 = 0,
    Dbw64 = 1,
    Dbw128 = 2,
}

impl Dbw {
    /// The width of `dcfg1`'s bus (`macb_dbw`).
    pub fn for_dcfg1(dcfg1: Dcfg1) -> Self {
        match dcfg1.dbwdef() {
            DBWDEF_128 => Dbw::Dbw128,
            DBWDEF_64 => Dbw::Dbw64,
            _ => Dbw::Dbw32,
        }
    }
}

impl From<u8> for Dbw {
    fn from(value: u8) -> Self {
        match value & 0x3 {
            0 => Dbw::Dbw32,
            1 => Dbw::Dbw64,
            _ => Dbw::Dbw128,
        }
    }
}

impl From<Dbw> for u8 {
    fn from(value: Dbw) -> Self {
        value as u8
    }
}

/// `MAN.SOF` for a clause 22 frame (`MACB_MAN_C22_SOF`).
pub const MAN_SOF_C22: u8 = 1;
/// `MAN.RW` for a write (`MACB_MAN_C22_WRITE`).
pub const MAN_WRITE: u8 = 1;
/// `MAN.RW` for a read (`MACB_MAN_C22_READ`).
pub const MAN_READ: u8 = 2;
/// `MAN.CODE` (`MACB_MAN_C22_CODE`).
pub const MAN_CODE: u8 = 2;

/// The divider of the MDC clock (`GEM_CLK_DIV*`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum MdcDiv {
    Div8 = 0,
    Div16 = 1,
    Div32 = 2,
    Div48 = 3,
    Div64 = 4,
    Div96 = 5,
    Div128 = 6,
    Div224 = 7,
}

impl MdcDiv {
    /// The divider that keeps MDC at or below 2.5 MHz from `pclk_hz` (`gem_mdc_clk_div`).
    pub fn for_pclk(pclk_hz: u64) -> Self {
        match pclk_hz {
            ..=20_000_000 => MdcDiv::Div8,
            ..=40_000_000 => MdcDiv::Div16,
            ..=80_000_000 => MdcDiv::Div32,
            ..=120_000_000 => MdcDiv::Div48,
            ..=160_000_000 => MdcDiv::Div64,
            ..=240_000_000 => MdcDiv::Div96,
            ..=320_000_000 => MdcDiv::Div128,
            _ => MdcDiv::Div224,
        }
    }
}

impl From<u8> for MdcDiv {
    fn from(value: u8) -> Self {
        match value & 0x7 {
            0 => MdcDiv::Div8,
            1 => MdcDiv::Div16,
            2 => MdcDiv::Div32,
            3 => MdcDiv::Div48,
            4 => MdcDiv::Div64,
            5 => MdcDiv::Div96,
            6 => MdcDiv::Div128,
            _ => MdcDiv::Div224,
        }
    }
}

impl From<MdcDiv> for u8 {
    fn from(value: MdcDiv) -> Self {
        value as u8
    }
}

bitfield::bitfield! {
    /// The first word of a receive descriptor (`macb_dma_desc.addr`).
    #[derive(Copy, Clone, PartialEq, Eq, Default)]
    pub struct RxAddr(pub u32);
    impl Debug;
    /// The controller wrote a frame to the buffer, which belongs to the driver (`MACB_RX_USED`).
    pub bool, used, set_used: 0;
    /// The last descriptor of the ring (`MACB_RX_WRAP`).
    pub bool, wrap, set_wrap: 1;
    /// Bits 31:2 of the buffer's address; the buffer is 4 byte aligned (`MACB_RX_WADDR`).
    pub u32, addr, set_addr: 31, 2;
}

bitfield::bitfield! {
    /// The second word of a receive descriptor, written by the controller (`macb_dma_desc.ctrl`).
    #[derive(Copy, Clone, PartialEq, Eq, Default)]
    pub struct RxStatus(pub u32);
    impl Debug;
    /// The length of the frame, with `NCFGR.JFRAME` (`MACB_RX_JFRMLEN`).
    pub u16, length, _: 13, 0;
    /// The buffer has the start of the frame (`MACB_RX_SOF`).
    pub bool, sof, _: 14;
    /// The buffer has the end of the frame (`MACB_RX_EOF`).
    pub bool, eof, _: 15;
}

bitfield::bitfield! {
    /// The second word of a transmit descriptor (`macb_dma_desc.ctrl`).
    #[derive(Copy, Clone, PartialEq, Eq, Default)]
    pub struct TxCtrl(pub u32);
    impl Debug;
    /// The length of the buffer (`MACB_TX_FRMLEN`).
    pub u16, length, set_length: 13, 0;
    /// The last buffer of the frame (`MACB_TX_LAST`).
    pub bool, last, set_last: 15;
    /// The frame has its FCS: don't append one (`MACB_TX_NOCRC`).
    pub bool, nocrc, set_nocrc: 16;
    /// The frame ran out of descriptors (`MACB_TX_BUF_EXHAUSTED`).
    pub bool, buf_exhausted, _: 27;
    /// Transmit underrun (`MACB_TX_UNDERRUN`).
    pub bool, underrun, _: 28;
    /// The retry limit was exceeded, or a bus error (`MACB_TX_ERROR`).
    pub bool, error, _: 29;
    /// The last descriptor of the ring (`MACB_TX_WRAP`).
    pub bool, wrap, set_wrap: 30;
    /// The descriptor belongs to the driver. The controller sets it in the first descriptor of a
    /// frame it transmitted (`MACB_TX_USED`).
    pub bool, used, set_used: 31;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mdc_div_for_pclk() {
        // RP1's clk_sys, which feeds pclk: 200 MHz / 96 = 2.08 MHz.
        assert_eq!(MdcDiv::for_pclk(200_000_000), MdcDiv::Div96);
        assert_eq!(MdcDiv::for_pclk(20_000_000), MdcDiv::Div8);
        assert_eq!(MdcDiv::for_pclk(500_000_000), MdcDiv::Div224);
    }

    #[test]
    fn irqs() {
        // MACB_RX_INT_FLAGS | MACB_TX_INT_FLAGS | MACB_BIT(HRESP): RCOMP, TXUBR, TUND, RLE, TXERR,
        // TCOMP, ROVR and HRESP.
        assert_eq!(u32::from(Irqs::enabled()), 0x0cfa);
    }
}
