use super::{DeviceNovelty, KnownDevice};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceNoveltyDecision {
    pub novelty: DeviceNovelty,

    /// Whether the user had any recorded device before this login
    pub had_devices_before: bool,

    /// The recorded device this login was matched against, if any
    pub matched_device: Option<KnownDevice>,
}
