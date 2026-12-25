use std::collections::VecDeque;

/// Optional sequential FIFO paste stack for multi-field form entry.
#[derive(Debug, Default)]
pub struct PasteStack<T> {
    queue: VecDeque<T>,
}

impl<T> PasteStack<T> {
    pub fn new() -> Self {
        Self {
            queue: VecDeque::new(),
        }
    }

    pub fn push(&mut self, item: T) {
        self.queue.push_back(item);
    }

    pub fn pop_next(&mut self) -> Option<T> {
        self.queue.pop_front()
    }

    /// Non-destructive advance: pops the head item only after paste succeeded.
    pub fn confirm_sent(&mut self, paste_succeeded: bool) -> Option<T> {
        if paste_succeeded {
            self.queue.pop_front()
        } else {
            None
        }
    }

    pub fn peek(&self) -> Option<&T> {
        self.queue.front()
    }

    pub fn clear(&mut self) {
        self.queue.clear();
    }

    pub fn len(&self) -> usize {
        self.queue.len()
    }

    pub fn is_empty(&self) -> bool {
        self.queue.is_empty()
    }
}
