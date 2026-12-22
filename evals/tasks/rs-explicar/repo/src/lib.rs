use std::sync::atomic::{AtomicU64, Ordering};

pub fn contar(total: &AtomicU64) {
    let atual = total.load(Ordering::SeqCst);
    total.store(atual + 1, Ordering::SeqCst);
}
