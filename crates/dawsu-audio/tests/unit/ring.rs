use super::*;
use std::sync::atomic::AtomicUsize;

#[test]
fn fifo_wraparound_and_full_rejection() {
    let (mut tx, mut rx) = spsc_ring::<usize, 4>();
    assert!(rx.is_empty());
    assert_eq!(tx.try_push(10), Ok(()));
    assert_eq!(tx.try_push(20), Ok(()));
    assert_eq!(tx.try_push(30), Ok(()));
    assert_eq!(tx.try_push(40), Ok(()));
    assert_eq!(tx.try_push(50), Err(50));
    assert_eq!(rx.len(), 4);
    assert_eq!(rx.try_pop(), Some(10));
    assert_eq!(rx.try_pop(), Some(20));
    assert_eq!(tx.try_push(50), Ok(()));
    assert_eq!(tx.try_push(60), Ok(()));
    assert_eq!(tx.try_push(70), Err(70));
    assert_eq!(rx.try_pop(), Some(30));
    assert_eq!(rx.try_pop(), Some(40));
    assert_eq!(rx.try_pop(), Some(50));
    assert_eq!(rx.try_pop(), Some(60));
    assert_eq!(rx.try_pop(), None);
}

#[test]
fn drop_cleans_up_unconsumed_elements() {
    struct DropCount(Arc<AtomicUsize>);
    impl Drop for DropCount {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }
    let dropped = Arc::new(AtomicUsize::new(0));
    {
        let (mut tx, mut rx) = spsc_ring::<DropCount, 8>();
        for _ in 0..5 {
            assert!(tx.try_push(DropCount(dropped.clone())).is_ok());
        }
        assert!(rx.try_pop().is_some());
        assert_eq!(dropped.load(Ordering::Relaxed), 1);
    }
    assert_eq!(dropped.load(Ordering::Relaxed), 5);
}

#[test]
fn concurrent_spsc_preserves_order_across_ten_thousand_items() {
    let (mut tx, mut rx) = spsc_ring::<usize, 64>();
    let total = 10_000;
    let producer = std::thread::spawn(move || {
        for i in 0..total {
            let mut v = i;
            while let Err(rejected) = tx.try_push(v) {
                v = rejected;
                std::thread::yield_now();
            }
        }
    });
    let mut received = Vec::with_capacity(total);
    while received.len() < total {
        if let Some(v) = rx.try_pop() {
            received.push(v);
        } else {
            std::thread::yield_now();
        }
    }
    producer.join().unwrap();
    let expected: Vec<usize> = (0..total).collect();
    assert_eq!(received, expected);
}
