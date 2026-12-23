use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use crate::kiid::Kiid;

use super::code::DrcCode;

pub type PadErrors = Vec<(u32, DrcCode, String)>;
pub type Parity = Option<(DrcCode, String)>;

#[derive(Debug, Default)]
pub struct FootprintMemo {
    pub(super) pads: HashMap<Kiid, Arc<PadErrors>>,
    pub(super) parity: HashMap<Kiid, Parity>,
}

impl FootprintMemo {
    #[cfg(test)]
    pub(super) fn heap_bytes(&self) -> usize {
        let text = |message: &String| message.capacity();
        self.pads.len() * std::mem::size_of::<(Kiid, Arc<PadErrors>)>()
            + self.pads.values().map(|errors| errors.iter().map(|(_, _, message)| std::mem::size_of::<(u32, DrcCode, String)>() + text(message)).sum::<usize>()).sum::<usize>()
            + self.parity.len() * std::mem::size_of::<(Kiid, Parity)>()
            + self.parity.values().flatten().map(|(_, message)| text(message)).sum::<usize>()
    }
}

#[derive(Default)]
pub(super) struct FootprintCarry {
    base: Option<(Arc<FootprintMemo>, Arc<HashSet<Kiid>>)>,
    skipped: Arc<HashSet<Kiid>>,
    next: Mutex<FootprintMemo>,
}

impl FootprintCarry {
    pub(super) fn new(base: Option<(Arc<FootprintMemo>, Arc<HashSet<Kiid>>)>, skipped: Arc<HashSet<Kiid>>) -> FootprintCarry {
        FootprintCarry { base, skipped, next: Mutex::default() }
    }

    fn kept<T: Clone>(&self, uuid: Kiid, of: impl FnOnce(&FootprintMemo) -> &HashMap<Kiid, T>) -> Option<T> {
        let (memo, changed) = self.base.as_ref()?;
        (!changed.contains(&uuid) && !self.skipped.contains(&uuid)).then(|| of(memo).get(&uuid).cloned()).flatten()
    }

    pub(super) fn pad_errors(&self, uuid: Kiid, check: impl FnOnce() -> PadErrors) -> Arc<PadErrors> {
        let errors = self.kept(uuid, |memo| &memo.pads).unwrap_or_else(|| Arc::new(check()));
        if !self.skipped.contains(&uuid) {
            self.next.lock().expect("the lock is not poisoned").pads.insert(uuid, errors.clone());
        }
        errors
    }

    pub(super) fn parity(&self, uuid: Kiid, check: impl FnOnce() -> Option<Parity>) -> Parity {
        let result = self.kept(uuid, |memo| &memo.parity).or_else(check);
        if let Some(result) = result.as_ref().filter(|_| !self.skipped.contains(&uuid)) {
            self.next.lock().expect("the lock is not poisoned").parity.insert(uuid, result.clone());
        }
        result.flatten()
    }

    pub(super) fn take(&self) -> FootprintMemo {
        std::mem::take(&mut *self.next.lock().expect("the lock is not poisoned"))
    }
}
