use super::*;

    #[test]
    fn active_show_rebind_keeps_material_states_and_textures() {
        let mut engine = test_engine("rebind");
        let generation = open(&mut engine, &sha('a'), 10);
        let key = engine.current_key().unwrap();
        let ctx = Context::default();
        assert!(engine.insert_texture(&ctx, key.clone(), image()));
        engine.states.insert(key.clone(), PreviewState::Ready);
        let material = engine.material().cloned().unwrap();
        assert!(engine.rebind_document_for_active_show());
        assert_eq!(engine.material(), Some(&material), "материал и SHA не меняются");
        assert_ne!(engine.generation, generation, "поколение документа обновлено");
        assert!(engine.document.is_none());
        assert!(engine.textures.contains_key(&key), "GPU-текстура сохраняется");
        assert_eq!(engine.state(&key), PreviewState::Ready, "готовая миниатюра сохраняется");
        assert!(matches!(
            engine.tick().into_iter().next(),
            Some(PreviewAction::Open { .. })
        ));
    }

    #[test]
    fn stale_generation_results_do_not_change_new_material_state() {
        let mut engine = test_engine("stale");
        engine.select_material(&sha('a'), "deck.pptx", "deck.pptx");
        let (old_generation, old_request) = match engine.tick().into_iter().next().unwrap() {
            PreviewAction::Open { generation, request_id, .. } => (generation, request_id),
            other => panic!("expected Open, got {other:?}"),
        };
        engine.select_material(&sha('b'), "deck.pptx", "deck.pptx");
        assert!(
            engine.tick().is_empty(),
            "новый материал не открывается, пока Open A не завершён"
        );
        engine.on_open(old_generation, old_request, Ok((20, 10.0, 5.625)));
        assert_eq!(engine.total_slides(), None, "старый Open не задаёт слайды B");
        let close = engine.tick().into_iter().next().expect("Close A");
        let (close_generation, close_request) = match close {
            PreviewAction::Close { generation, request_id } => (generation, request_id),
            other => panic!("expected Close A, got {other:?}"),
        };
        assert_eq!(close_generation, old_generation);
        engine.on_close(close_generation, close_request, Ok(()));
        let (new_generation, new_request) = match engine.tick().into_iter().next().unwrap() {
            PreviewAction::Open { generation, request_id, .. } => (generation, request_id),
            other => panic!("expected Open B, got {other:?}"),
        };
        assert_ne!(old_generation, new_generation);
        engine.on_open(new_generation, new_request, Ok((5, 10.0, 5.625)));
        assert_eq!(engine.total_slides(), Some(5));
        let key = engine.current_key().unwrap();
        assert_eq!(key.sha256, sha('b'));
    }

    #[test]
    fn material_change_while_open_a_in_flight_closes_late_document_before_b() {
        let mut engine = test_engine("open-a-then-b");
        engine.select_material(&sha('a'), "a.pptx", "a.pptx");
        let (old_gen, old_req) = match engine.tick().into_iter().next().unwrap() {
            PreviewAction::Open { generation, request_id, .. } => (generation, request_id),
            other => panic!("expected Open A, got {other:?}"),
        };
        engine.select_material(&sha('b'), "b.pptx", "b.pptx");
        assert!(engine.tick().is_empty(), "B waits for Open A result");
        engine.on_open(old_gen, old_req, Ok((20, 10.0, 5.625)));
        assert_eq!(engine.total_slides(), None, "A must not define B");
        let (close_gen, close_req) = match engine.tick().into_iter().next().unwrap() {
            PreviewAction::Close { generation, request_id } => (generation, request_id),
            other => panic!("expected Close A, got {other:?}"),
        };
        assert_eq!(close_gen, old_gen);
        engine.on_close(close_gen, close_req, Ok(()));
        let (new_gen, new_req) = match engine.tick().into_iter().next().unwrap() {
            PreviewAction::Open { generation, request_id, .. } => (generation, request_id),
            other => panic!("expected Open B, got {other:?}"),
        };
        engine.on_open(new_gen, new_req, Ok((5, 10.0, 5.625)));
        assert_eq!(engine.total_slides(), Some(5));
    }

    #[test]
    fn snapshot_does_not_overwrite_existing_foreign_file() {
        let dir = temp_dir("snapshot-foreign");
        let source = dir.join("deck.pptx");
        write_bytes(&source, b"source bytes");
        let snapshot = dir.join(".presentator-preview-ns-1-a-deck.pptx");
        write_bytes(&snapshot, b"user bytes");
        let result = prepare_snapshot(&source, &snapshot, None, &AtomicBool::new(false));
        assert!(result.is_err(), "чужой файл не перезаписывается");
        assert_eq!(std::fs::read(&snapshot).unwrap(), b"user bytes");
        assert_eq!(std::fs::read(&source).unwrap(), b"source bytes");
    }

    #[test]
    fn failed_snapshot_does_not_publish_and_keeps_source() {
        let dir = temp_dir("snapshot-missing-parent");
        let source = dir.join("deck.pptx");
        write_bytes(&source, b"source bytes");
        let missing = dir.join("missing-subdir");
        let snapshot = missing.join(".presentator-preview-ns-3-a-deck.pptx");
        let result = prepare_snapshot(&source, &snapshot, None, &AtomicBool::new(false));
        assert!(result.is_err(), "недоступный каталог не считается успехом");
        assert!(!snapshot.exists());
        assert_eq!(std::fs::read(&source).unwrap(), b"source bytes");
    }

    #[test]
    fn publish_snapshot_never_overwrites_existing_destination() {
        let dir = temp_dir("snapshot-publish-race");
        std::fs::create_dir_all(&dir).unwrap();
        let part = dir.join("snapshot.part");
        let dest = dir.join("snapshot.pptx");
        write_bytes(&part, b"ours");
        write_bytes(&dest, b"foreign");
        let error = publish_snapshot(&part, &dest).expect_err("перезапись запрещена");
        assert!(
            error.contains("не перезаписывается") || error.contains("невозможна"),
            "{error}"
        );
        assert_eq!(std::fs::read(&dest).unwrap(), b"foreign");
        assert!(!part.exists(), "свой временный файл убран");
    }

    #[test]
    fn foreign_snapshot_and_part_are_never_removed_automatically() {
        let dir = temp_dir("snapshot-foreign-leftovers");
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("deck.pptx");
        write_bytes(&source, b"source bytes");
        let foreign_snapshot = dir.join(
            ".presentator-preview-0123abcd-999999-deadbeef-1-a-other.pptx",
        );
        let foreign_part = dir.join(
            ".presentator-preview-0123abcd-999999-deadbeef-2-b-other.pptx.part",
        );
        write_bytes(&foreign_snapshot, b"other snapshot");
        write_bytes(&foreign_part, b"other part");
        let old = std::fs::File::options()
            .write(true)
            .open(&foreign_part)
            .unwrap();
        old.set_modified(SystemTime::now() - Duration::from_secs(7200))
            .unwrap();
        drop(old);
        let own = dir.join(".presentator-preview-ns-7-c-deck.pptx");
        prepare_snapshot(&source, &own, None, &AtomicBool::new(false)).unwrap();
        assert_eq!(
            std::fs::read(&foreign_snapshot).unwrap(),
            b"other snapshot",
            "чужой снимок не удаляется автоматически"
        );
        assert_eq!(
            std::fs::read(&foreign_part).unwrap(),
            b"other part",
            "чужой .part не удаляется автоматически, даже старый"
        );
        assert!(own.exists());
    }

    #[cfg(windows)]
    #[test]
    fn snapshot_does_not_follow_or_delete_symlink() {
        use std::os::windows::fs::symlink_file;
        let dir = temp_dir("snapshot-symlink");
        let source = dir.join("deck.pptx");
        write_bytes(&source, b"source bytes");
        let target = dir.join("user-file.pptx");
        write_bytes(&target, b"user bytes");
        let snapshot = dir.join(".presentator-preview-ns-5-a-deck.pptx");
        if symlink_file(&target, &snapshot).is_err() {
            return; // Windows без прав на symlink — сценарий не применим.
        }
        let result = prepare_snapshot(&source, &snapshot, None, &AtomicBool::new(false));
        assert!(result.is_err(), "symlink не считается готовым снимком");
        assert!(snapshot.symlink_metadata().unwrap().file_type().is_symlink());
        assert_eq!(std::fs::read(&target).unwrap(), b"user bytes");
    }
