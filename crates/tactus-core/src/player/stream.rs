use crate::audio::{Loaded, Loader};

pub(super) struct StreamState {
    pub(super) loader: Loader,
    pub(super) generation: u64,
    pub(super) prefetched: Option<(String, Loaded)>,
    pub(super) retries: Option<usize>,
    prefetching: Option<String>,
}

impl StreamState {
    pub(super) fn new(loader: Loader) -> Self {
        Self { loader, generation: 0, prefetched: None, retries: None, prefetching: None }
    }

    pub(super) fn reset(&mut self) {
        self.generation += 1;
        self.prefetched = None;
        self.retries = None;
    }

    pub(super) fn take_prefetched(&mut self, id: &str) -> Option<Loaded> {
        match self.prefetched.take() {
            Some((prefetched, loaded)) if prefetched == id && !loaded.failed() => Some(loaded),
            _ => None,
        }
    }

    pub(super) fn has_prefetched(&self, id: &str) -> bool {
        self.prefetched.as_ref().is_some_and(|(prefetched, _)| prefetched == id)
    }

    pub(super) fn can_prefetch(&self) -> bool {
        self.prefetching.is_none() && self.prefetched.is_none()
    }

    pub(super) fn begin_prefetch(&mut self, id: &str) {
        self.prefetching = Some(id.to_owned());
    }

    pub(super) fn finish_prefetch(&mut self, loaded: Option<Loaded>) {
        if let (Some(id), Some(loaded)) = (self.prefetching.take(), loaded) {
            self.prefetched = Some((id, loaded));
        }
    }

    pub(super) fn next_retry(&mut self) -> usize {
        let attempt = self.retries.unwrap_or_default();
        self.retries = Some(attempt + 1);
        attempt
    }

    pub(super) fn recovered(&mut self) -> bool {
        self.retries.take().is_some()
    }
}
