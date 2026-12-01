use super::*;

#[test]
fn guest_snapshot_does_not_advance_overdue_recurring_tasks() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("test.sqlite");
    crate::database::initialize(&path).unwrap();
    let mut db = crate::database::open(&path).unwrap();
    db.execute_batch(
        "INSERT INTO users (id, username, first_name, last_name, password_hash)
         VALUES (1, 'alex', 'Alex', 'One', 'test');",
    )
    .unwrap();
    apply(
        &mut db,
        "2026-11-23".parse().unwrap(),
        1,
        Change::Create {
            title: "Feed hens".into(),
            description: String::new(),
            due: "2026-11-23".into(),
            assignee: Some(1),
            repeat: Repeat::Daily,
        },
    )
    .unwrap();
    db.pragma_update(None, "query_only", true).unwrap();
    let tasks = snapshot(&db, "2026-11-24".parse().unwrap()).unwrap();
    assert!(tasks.members.is_empty());
    assert_eq!(tasks.tasks.len(), 1);
    assert_eq!(tasks.tasks[0].status, "open");
}

#[test]
fn migration_and_one_off_completion_preserve_reporter_and_assignment() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("test.sqlite");
    let mut db = crate::database::open(&path).unwrap();
    db.execute_batch("CREATE TABLE schema_migrations (version INTEGER PRIMARY KEY);")
        .unwrap();
    db.execute_batch(include_str!("../migrations/001_accounts.sql"))
        .unwrap();
    db.execute_batch(
        "INSERT INTO schema_migrations VALUES (1);
         INSERT INTO users VALUES (1, 'alex', 'Alex', 'One', 'test', 0),
                                  (2, 'sam', 'Sam Lee', 'Two', 'test', 0);",
    )
    .unwrap();
    crate::database::initialize(&path).unwrap();
    let today = "2026-11-24".parse().unwrap();
    apply(
        &mut db,
        today,
        1,
        Change::Create {
            title: "Muck out".into(),
            description: "Bring gloves".into(),
            due: "2026-11-23".into(),
            assignee: Some(1),
            repeat: Repeat::Once,
        },
    )
    .unwrap();
    apply(&mut db, today, 2, Change::Complete { id: 1 }).unwrap();
    db.execute("UPDATE todos SET completed_at = 42", [])
        .unwrap();
    apply(&mut db, today, 1, Change::Complete { id: 1 }).unwrap();
    let completion = db
        .query_row("SELECT completed_by, completed_at FROM todos", [], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?))
        })
        .unwrap();
    assert_eq!(completion, (2, 42));
    let tasks = list(&mut db, today).unwrap();
    assert_eq!(tasks.tasks[0].reporter, "Alex One");
    assert_eq!(tasks.tasks[0].assignee_id, Some(2));
    assert_eq!(
        tasks.tasks[0].assignee_first_name.as_deref(),
        Some("Sam Lee")
    );
    assert_eq!(tasks.tasks[0].assignee.as_deref(), Some("Sam Lee Two"));
    assert_eq!(tasks.members[1].id, 2);
    assert_eq!(tasks.members[1].name, "Sam Lee");
    assert_eq!(tasks.tasks[0].description.as_deref(), Some("Bring gloves"));
    apply(&mut db, today, 2, Change::Reopen { id: 1 }).unwrap();
    let task = &list(&mut db, today).unwrap().tasks[0];
    assert_eq!(task.assignee_id, Some(1));
    assert_eq!(task.status, "open");
}

#[test]
fn repeat_copies_one_description_at_a_time_and_keeps_edits_on_undo() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("test.sqlite");
    crate::database::initialize(&path).unwrap();
    let mut db = crate::database::open(&path).unwrap();
    db.execute_batch(
        "INSERT INTO users (id, username, first_name, last_name, password_hash)
         VALUES (1, 'alex', 'Alex', 'One', 'test'), (2, 'sam', 'Sam', 'Two', 'test');",
    )
    .unwrap();
    let monday = "2026-11-23".parse().unwrap();
    let tuesday = "2026-11-24".parse().unwrap();
    let next_monday = "2026-11-30".parse().unwrap();
    apply(
        &mut db,
        monday,
        1,
        Change::Create {
            title: "Muck out".into(),
            description: "Bring gloves".into(),
            due: "2026-11-23".into(),
            assignee: Some(1),
            repeat: Repeat::Weekly,
        },
    )
    .unwrap();
    assert_eq!(list(&mut db, tuesday).unwrap().tasks.len(), 1);
    apply(&mut db, tuesday, 2, Change::Complete { id: 1 }).unwrap();
    let tasks = list(&mut db, tuesday).unwrap().tasks;
    assert_eq!(tasks.len(), 2);
    assert_eq!(tasks[1].description.as_deref(), Some("Bring gloves"));
    assert_eq!(tasks[1].assignee_id, Some(1));
    assert_eq!(tasks[1].reporter, "Alex One");
    apply(
        &mut db,
        tuesday,
        2,
        Change::Describe {
            id: 2,
            description: "Bring a bucket".into(),
        },
    )
    .unwrap();
    apply(&mut db, tuesday, 2, Change::Reopen { id: 1 }).unwrap();
    assert!(apply(&mut db, next_monday, 2, Change::Complete { id: 1 }).is_err());
    let tasks = list(&mut db, next_monday).unwrap().tasks;
    assert_eq!(tasks.len(), 2);
    assert_eq!(tasks[0].status, "failed");
    assert_eq!(tasks[1].description.as_deref(), Some("Bring a bucket"));
    apply(&mut db, next_monday, 2, Change::Complete { id: 2 }).unwrap();
    apply(&mut db, next_monday, 1, Change::Complete { id: 2 }).unwrap();
    let tasks = list(&mut db, next_monday).unwrap().tasks;
    assert_eq!(tasks.len(), 3);
    assert_eq!(tasks[1].assignee_id, Some(2));
    assert_eq!(tasks[2].description.as_deref(), Some("Bring a bucket"));
    let after_downtime = "2026-12-21".parse().unwrap();
    let tasks = list(&mut db, after_downtime).unwrap().tasks;
    let status: Vec<_> = tasks.iter().map(|task| task.status.as_str()).collect();
    assert_eq!(status, ["completed", "failed", "open"]);
    assert_eq!(tasks[1].due, "2026-12-14");
    assert_eq!(tasks[2].due, "2026-12-21");
    assert!(apply(&mut db, after_downtime, 2, Change::Reopen { id: 2 }).is_err());
    apply(&mut db, after_downtime, 2, Change::Complete { id: 2 }).unwrap();
    assert!(
        list(&mut db, after_downtime).unwrap().tasks == tasks,
        "a completion retry should leave the current occurrence and retained history unchanged"
    );
}

#[test]
fn edits_open_repeats_and_preserves_history_when_rescheduling() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("test.sqlite");
    crate::database::initialize(&path).unwrap();
    let mut db = crate::database::open(&path).unwrap();
    db.execute(
        "INSERT INTO users (id, username, first_name, last_name, password_hash)
         VALUES (1, 'alex', 'Alex', 'One', 'test')",
        [],
    )
    .unwrap();
    let today = "2026-11-23".parse().unwrap();
    apply(
        &mut db,
        today,
        1,
        Change::Create {
            title: "Muck out".into(),
            description: "Bring gloves".into(),
            due: "2026-11-23".into(),
            assignee: Some(1),
            repeat: Repeat::Weekly,
        },
    )
    .unwrap();
    apply(&mut db, today, 1, Change::Complete { id: 1 }).unwrap();
    apply(&mut db, today, 1, Change::Reopen { id: 1 }).unwrap();
    let edit = |id, title: &str, due: &str, repeat| Change::EditRepeat {
        id,
        title: title.into(),
        description: "Bring a bucket".into(),
        due: due.into(),
        assignee: None,
        repeat,
    };

    assert_eq!(
        apply(
            &mut db,
            today,
            1,
            edit(1, " \t ", "2026-11-23", Repeat::Weekly)
        ),
        Err("Enter a task title.")
    );
    apply(
        &mut db,
        today,
        1,
        edit(1, "  Clean the coop  ", "2026-11-23", Repeat::Weekly),
    )
    .unwrap();
    let tasks = list(&mut db, today).unwrap().tasks;
    assert_eq!(tasks[0].title, "Clean the coop");
    assert_eq!(tasks[1].title, "Clean the coop");
    assert_eq!(tasks[0].description.as_deref(), Some("Bring a bucket"));
    assert_eq!(tasks[0].assignee_id, None);

    apply(&mut db, today, 1, Change::Complete { id: 1 }).unwrap();
    assert!(apply(
        &mut db,
        today,
        1,
        edit(1, "Past task", "2026-11-30", Repeat::Weekly)
    )
    .is_err());
    assert!(apply(
        &mut db,
        today,
        1,
        edit(2, "Past task", "2026-11-23", Repeat::Weekly)
    )
    .is_err());
    apply(
        &mut db,
        today,
        1,
        edit(2, "Sweep the coop", "2027-01-31", Repeat::Monthly),
    )
    .unwrap();
    assert!(apply(&mut db, today, 1, Change::Reopen { id: 1 }).is_err());
    apply(&mut db, today, 1, Change::Complete { id: 1 }).unwrap();
    apply(&mut db, today, 1, Change::Complete { id: 2 }).unwrap();
    let mut reopened = crate::database::open(&path).unwrap();
    let tasks = list(&mut reopened, today).unwrap().tasks;
    let titles: Vec<_> = tasks.iter().map(|task| task.title.as_str()).collect();
    assert_eq!(
        titles,
        ["Clean the coop", "Sweep the coop", "Sweep the coop"]
    );
    assert!(!tasks[0].can_reopen);
    assert_eq!(tasks[0].due, "2026-11-23");
    assert_eq!(tasks[1].due, "2027-01-31");
    assert_eq!(tasks[2].due, "2027-02-28");
    assert_eq!(tasks[2].assignee_id, None);
    // Editing details on February's occurrence keeps the January anchor.
    apply(
        &mut reopened,
        today,
        1,
        edit(tasks[2].id, "Sweep the coop", "2027-02-28", Repeat::Monthly),
    )
    .unwrap();
    apply(
        &mut reopened,
        today,
        1,
        Change::Complete { id: tasks[2].id },
    )
    .unwrap();
    assert_eq!(
        list(&mut reopened, today).unwrap().tasks[3].due,
        "2027-03-31"
    );
}

#[test]
fn deleting_a_repeat_removes_open_tasks_and_keeps_history_closed() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("test.sqlite");
    crate::database::initialize(&path).unwrap();
    let mut db = crate::database::open(&path).unwrap();
    db.execute(
        "INSERT INTO users (id, username, first_name, last_name, password_hash)
         VALUES (1, 'alex', 'Alex', 'One', 'test')",
        [],
    )
    .unwrap();
    let today = "2026-11-23".parse().unwrap();
    let create = |repeat| Change::Create {
        title: "Put the bins out".into(),
        description: String::new(),
        due: "2026-11-23".into(),
        assignee: Some(1),
        repeat,
    };
    apply(&mut db, today, 1, create(Repeat::Weekly)).unwrap();
    apply(&mut db, today, 1, Change::Complete { id: 1 }).unwrap();
    apply(&mut db, today, 1, Change::Complete { id: 2 }).unwrap();
    apply(&mut db, today, 1, Change::Reopen { id: 2 }).unwrap();
    assert_eq!(list(&mut db, today).unwrap().tasks.len(), 3);

    apply(&mut db, today, 1, Change::DeleteRepeat { id: 2 }).unwrap();
    let tasks = list(&mut db, today).unwrap().tasks;
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].id, 1);
    assert_eq!(tasks[0].status, "completed");
    assert!(!tasks[0].can_reopen);
    assert!(apply(&mut db, today, 1, Change::Reopen { id: 1 }).is_err());
    apply(&mut db, today, 1, Change::Complete { id: 1 }).unwrap();

    let later = "2027-01-01".parse().unwrap();
    assert_eq!(list(&mut db, later).unwrap().tasks.len(), 1);
    apply(&mut db, today, 1, create(Repeat::Once)).unwrap();
    assert!(apply(&mut db, today, 1, Change::Complete { id: 3 }).is_err());
    let tasks = list(&mut db, later).unwrap().tasks;
    let open = tasks.iter().find(|task| task.status == "open").unwrap();
    assert!(open.id > 3);
    assert!(open.recurrence.is_none());
    assert!(apply(&mut db, today, 1, Change::DeleteRepeat { id: open.id }).is_err());
}

#[test]
fn catch_up_keeps_only_the_latest_miss_and_expires_it_on_day_seven() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("test.sqlite");
    crate::database::initialize(&path).unwrap();
    let mut db = crate::database::open(&path).unwrap();
    db.execute(
        "INSERT INTO users (id, username, first_name, last_name, password_hash)
         VALUES (1, 'alex', 'Alex', 'One', 'test')",
        [],
    )
    .unwrap();
    let start = "2026-11-23".parse().unwrap();
    let create = |title: &str, repeat| Change::Create {
        title: title.into(),
        description: String::new(),
        due: "2026-11-23".into(),
        assignee: None,
        repeat,
    };
    apply(&mut db, start, 1, create("Daily chore", Repeat::Daily)).unwrap();
    apply(&mut db, start, 1, create("Monthly chore", Repeat::Monthly)).unwrap();

    let thursday = "2026-11-26".parse().unwrap();
    let tasks = list(&mut db, thursday).unwrap().tasks;
    let misses: Vec<_> = tasks
        .iter()
        .filter(|task| task.status == "failed")
        .collect();
    assert_eq!(misses.len(), 1);
    assert_eq!(misses[0].due, "2026-11-25");
    let daily_open = tasks
        .iter()
        .find(|task| task.title == "Daily chore" && task.status == "open")
        .unwrap();
    apply(
        &mut db,
        thursday,
        1,
        Change::DeleteRepeat { id: daily_open.id },
    )
    .unwrap();

    // There was no access on December 23 when the monthly task became missed.
    let day_six = "2026-12-29".parse().unwrap();
    let tasks = list(&mut db, day_six).unwrap().tasks;
    assert_eq!(tasks.len(), 2);
    assert_eq!(tasks[0].status, "failed");
    assert_eq!(tasks[0].due, "2026-11-23");
    assert_eq!(tasks[1].due, "2026-12-23");
    apply(
        &mut db,
        day_six,
        1,
        Change::DeleteRepeat { id: tasks[1].id },
    )
    .unwrap();
    assert_eq!(list(&mut db, day_six).unwrap().tasks.len(), 1);

    let day_seven = "2026-12-30".parse().unwrap();
    assert!(apply(&mut db, day_seven, 1, Change::Complete { id: tasks[0].id }).is_err());
    let remaining: i64 = db
        .query_row("SELECT count(*) FROM todos", [], |row| row.get(0))
        .unwrap();
    assert_eq!(remaining, 0);
    assert!(list(&mut db, day_seven).unwrap().tasks.is_empty());
}

#[test]
fn monthly_repeats_return_to_the_original_day_after_short_months() {
    for (january, february, march) in [
        ("2026-01-31", "2026-02-28", "2026-03-31"),
        ("2028-01-31", "2028-02-29", "2028-03-31"),
    ] {
        let first = january.parse().unwrap();
        let next = next_date("monthly", first, first).unwrap();
        assert_eq!(next.to_string(), february);
        assert_eq!(
            next_date("monthly", first, next).unwrap().to_string(),
            march
        );
    }
    let first = "2026-12-31".parse().unwrap();
    assert_eq!(
        next_date("daily", first, first).unwrap().to_string(),
        "2027-01-01"
    );
}
