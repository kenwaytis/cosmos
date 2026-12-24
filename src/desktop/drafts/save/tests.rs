use super::super::{Drafts, Host, Snapshot};
use super::*;

fn initial(dir: &Path) -> Result<(Drafts, String)> {
    let mut draft = Draft::new(&Host::default(), "/work".into(), &Snapshot::default());
    draft.text = "initial".into();
    let id = draft.session.id.clone();
    let mut drafts = Drafts {
        items: vec![draft],
        ..Default::default()
    };
    drafts.save(dir, None)?;
    Ok((drafts, id))
}

#[test]
fn newest_pending_snapshot_reverts_in_flight_write_without_a_false_conflict() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();
    let (mut drafts, id) = initial(dir)?;
    let original = drafts.items.clone();
    let saver = &drafts.saver;

    let enqueue = |generation, items| {
        let (done, receipt) = async_channel::bounded(1);
        let leader = saver.enqueue(Job {
            dir: dir.to_owned(),
            generation,
            items,
            confirm: None,
            done,
        });
        (leader, receipt)
    };
    drafts.items[0].text = "already writing".into();
    let (leader, first) = enqueue(2, drafts.items.clone());
    assert!(leader);
    let active = saver.next().unwrap();
    drafts.items[0].text = "superseded".into();
    let (leader, superseded) = enqueue(3, drafts.items.clone());
    assert!(!leader);
    let (leader, final_save) = enqueue(4, original);
    assert!(!leader);
    assert_eq!(
        superseded.try_recv().unwrap_err(),
        async_channel::TryRecvError::Closed
    );

    saver.run(active);
    first.recv_blocking()??;
    assert_eq!(
        Drafts::load(dir)?.find(&id).unwrap().text,
        "already writing"
    );
    assert_eq!(
        final_save.try_recv().unwrap_err(),
        async_channel::TryRecvError::Empty
    );
    saver.drain();
    final_save.recv_blocking()??;
    assert_eq!(Drafts::load(dir)?.find(&id).unwrap().text, "initial");
    assert_eq!(drafts.find(&id).unwrap().text, "superseded");
    Ok(())
}

#[test]
fn saving_in_background_does_not_wait_for_a_locked_profile_and_flush_confirms_latest() -> Result<()>
{
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();
    let (mut drafts, id) = initial(dir)?;
    let profile_guard = identity::lock(dir)?;
    drafts.items[0].text = "typing".into();
    let earlier = drafts.submit(dir, None, true)?;
    assert_eq!(
        earlier.try_recv().unwrap_err(),
        async_channel::TryRecvError::Empty
    );
    assert_eq!(Drafts::load(dir)?.find(&id).unwrap().text, "initial");

    drafts.items[0].text = "send or exit now".into();
    drafts.items[0].sent = Some(drafts.items[0].fingerprint());
    let sent = drafts.items[0].sent.clone();
    let confirmation = drafts.submit(dir, Some(id.clone()), false)?;
    assert_eq!(
        confirmation.try_recv().unwrap_err(),
        async_channel::TryRecvError::Empty
    );
    drop(profile_guard);
    confirmation.recv_blocking()??;
    let saved = Drafts::load(dir)?;
    let saved = saved.find(&id).unwrap();
    assert_eq!(saved.text, "send or exit now");
    assert_eq!(saved.sent, sent);
    Ok(())
}

#[test]
fn old_snapshots_do_not_delete_later_identity_reservations() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();
    let (mut drafts, id) = initial(dir)?;
    let personal = "a".repeat(32);
    let profile_guard = identity::lock(dir)?;
    drafts.items[0].text = "background edit".into();
    let earlier = drafts.submit(dir, None, true)?;
    drafts.reserve_locked(dir, &Host::default(), &Snapshot::default(), &personal)?;
    drop(profile_guard);
    earlier.recv_blocking()??;
    let saved = Drafts::load(dir)?;
    assert_eq!(saved.find(&id).unwrap().text, "background edit");
    assert!(saved.find(&personal).unwrap().session.personal);

    // A later snapshot knows about the reservation and may delete it.
    drafts.items.retain(|d| d.session.id != personal);
    drafts.save(dir, None)?;
    assert!(Drafts::load(dir)?.find(&personal).is_none());
    Ok(())
}

#[test]
fn retrying_send_revalidates_the_same_fingerprint_against_other_windows() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();
    let (mut drafts, id) = initial(dir)?;
    drafts.items[0].sent = Some(drafts.items[0].fingerprint());
    drafts.save(dir, Some(id.clone()))?;
    let mut other = Drafts::load(dir)?;
    other.items[0].text = "edited in another window".into();
    other.items[0].sent = None;
    other.save(dir, None)?;
    assert!(drafts.save(dir, Some(id.clone())).is_err());
    assert_eq!(
        Drafts::load(dir)?.find(&id).unwrap().text,
        "edited in another window"
    );
    Ok(())
}

#[test]
fn background_save_keeps_concurrent_edits_and_new_drafts_from_other_windows() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();
    let (mut mine, id) = initial(dir)?;
    let mut other = Drafts::load(dir)?;
    mine.items[0].text = "my later edit".into();
    other.items[0].text = "other window's edit".into();
    let new = Draft::new(&Host::default(), "/other".into(), &Snapshot::default());
    let new_id = new.session.id.clone();
    other.items.push(new);
    other.save(dir, None)?;

    assert!(mine.submit(dir, None, true)?.recv_blocking()?.is_err());
    assert_eq!(mine.find(&id).unwrap().text, "my later edit");
    let saved = Drafts::load(dir)?;
    assert_eq!(saved.find(&id).unwrap().text, "other window's edit");
    assert_eq!(saved.find(&new_id).unwrap().session.path, "/other");
    Ok(())
}
