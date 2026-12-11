/// Which budget a rate limit belongs to. Used in keys, metrics and headers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LimitScope {
    ClientIp,
    Route,
    Service,
}

impl LimitScope {
    pub fn label(&self) -> &'static str {
        match self {
            Self::ClientIp => "client_ip",
            Self::Route => "route",
            Self::Service => "service",
        }
    }
}
