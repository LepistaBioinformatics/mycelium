/// Whether a login comes from a device already known for the user
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceNovelty {
    New,
    Known,
}
