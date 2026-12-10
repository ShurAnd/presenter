use super::*;

#[test]
fn command_rejects_unknown_or_not_ready_items_without_interrupting_show() {
    let mut a = test_app();
    open_pdf(&mut a, 1, 4);
    let generation = a.session.show_gen;
    a.session.items.push(Item { status: Status::Preparing, ..pdf_item(2, 10) });
    a.session.items.push(Item { status: Status::Error("invalid PDF".into()), ..pdf_item(3, 10) });
    for id in [999, 2, 3] {
        a.apply(Cmd::Open { id });
        assert_eq!(a.session.show.as_ref().unwrap().id, 1);
        assert_eq!(a.session.show_gen, generation);
    }
}

#[test]
fn command_removing_unrelated_item_preserves_active_show() {
    let mut a = test_app();
    open_pdf(&mut a, 10, 6);
    a.session.items.push(pdf_item(20, 3));
    a.apply(Cmd::Remove { id: 20 });
    assert_eq!(a.session.show.as_ref().unwrap().id, 10);
    a.apply(Cmd::Remove { id: 404 });
    assert_eq!(a.session.items.len(), 1);
}
