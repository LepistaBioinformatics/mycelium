/// Permit and deny flag lists as sent by a caller; `None` when omitted
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RequestedGuestFlags {
    /// The permit flags
    pub permit: Option<Vec<String>>,

    /// The deny flags
    pub deny: Option<Vec<String>>,
}

impl RequestedGuestFlags {
    /// Whether any of the two lists was sent
    pub fn is_present(&self) -> bool {
        self.permit.is_some() || self.deny.is_some()
    }
}

/// A guest flags update as sent by a caller, before validation
///
/// `replace` carries `permitFlags`/`denyFlags`; `add` and `remove` carry the
/// partial lists (`addPermitFlags`, `addDenyFlags`, `removePermitFlags`,
/// `removeDenyFlags`). The two forms cannot be mixed. `if_match` carries the
/// optional `ifMatch` precondition, with either form.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct GuestFlagsChangeRequest {
    /// The lists replacing the current ones
    pub replace: RequestedGuestFlags,

    /// The flags to add to the current ones
    pub add: RequestedGuestFlags,

    /// The flags to remove from the current ones
    pub remove: RequestedGuestFlags,

    /// The `flagsEtag` the caller read; the change applies only while the
    /// current lists still have it
    pub if_match: Option<String>,
}

impl GuestFlagsChangeRequest {
    /// A request carrying only the replacing lists
    pub fn replacing(
        permit: Option<Vec<String>>,
        deny: Option<Vec<String>>,
    ) -> Self {
        Self {
            replace: RequestedGuestFlags { permit, deny },
            ..Default::default()
        }
    }

    /// Whether any partial list was sent
    pub fn is_partial(&self) -> bool {
        self.add.is_present() || self.remove.is_present()
    }
}
