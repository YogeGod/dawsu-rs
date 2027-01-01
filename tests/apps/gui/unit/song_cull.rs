use super::{point_range, span_range};

#[test]
fn every_object_in_view_is_drawn_and_no_other() {
    // Sorted by start (as `timeline::song` sorts them): a long slider from 0 to 5000 crosses
    // the view 4000..6000 although it starts well left of it.
    let spans = [(0.0, 5000.0), (1000.0, 1200.0), (4500.0, 4600.0), (7000.0, 7500.0)];
    let max = spans.iter().map(|s| s.1 - s.0).fold(0.0, f64::max);
    let r = span_range(|i| spans[i].0, spans.len(), max, 4000.0, 6000.0);
    let shown: Vec<_> = spans[r].iter().filter(|s| s.1 >= 4000.0 && s.0 <= 6000.0).collect();
    assert_eq!(shown, vec![&(0.0, 5000.0), &(4500.0, 4600.0)], "the long slider stays, the far ones go");

    let points = [100.0, 3999.0, 4000.0, 5000.0, 6000.0, 6001.0];
    let r = point_range(|i| points[i], points.len(), 4000.0, 6000.0);
    assert_eq!(&points[r], &[4000.0, 5000.0, 6000.0]);
    // No objects, or none in view.
    {
        assert!(point_range(|_| 0.0, 0, 0.0, 10.0).is_empty());
        let points = [1.0, 2.0];
        assert!(point_range(|i| points[i], 2, 100.0, 200.0).is_empty());
        assert!(span_range(|i| points[i], 2, 0.5, 100.0, 200.0).is_empty());
    }
}
