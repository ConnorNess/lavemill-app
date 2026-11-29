use super::{validate_assignee, validate_due, validate_title, NewTask};
use crate::accounts::database_error;
use crate::todos::Repeat;
use chrono::{Datelike, Days, Months, NaiveDate};
use rusqlite::{params, Connection, OptionalExtension};

pub(super) fn edit_repeat(
    db: &Connection,
    today: &str,
    id: i64,
    task: NewTask,
) -> Result<(), &'static str> {
    let title = validate_title(&task.title)?;
    let due = validate_due(&task.due)?;
    validate_assignee(db, task.assignee)?;
    let frequency = frequency(task.repeat).ok_or("Choose a repeat frequency.")?;
    let (series_id, old_due, old_frequency): (i64, String, String) = db
        .query_row(
            "SELECT s.id, t.due, s.frequency FROM todos t JOIN todo_series s ON s.id = t.series_id
             WHERE t.id = ?1 AND t.status = 'open' AND s.retired = 0",
            [id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(database_error)?
        .ok_or("This task has changed. Refresh and try again.")?;

    if old_due != task.due || old_frequency != frequency {
        let overlaps_history = db
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM todos
                 WHERE series_id = ?1 AND status != 'open' AND due >= ?2)",
                params![series_id, task.due],
                |row| row.get::<_, bool>(0),
            )
            .map_err(database_error)?;
        if overlaps_history {
            return Err("Choose a due date after the last completed or missed occurrence.");
        }
        let following =
            next_date(frequency, due, due).ok_or("Choose an earlier due date for this repeat.")?;
        db.execute(
            "DELETE FROM todos WHERE series_id = ?1 AND status = 'open' AND id != ?2",
            params![series_id, id],
        )
        .map_err(database_error)?;
        db.execute(
            "UPDATE todos SET due = ?2, next_due = ?3 WHERE id = ?1",
            params![id, task.due, following.to_string()],
        )
        .map_err(database_error)?;
        db.execute(
            "UPDATE todo_series SET frequency = ?2, first_due = ?3 WHERE id = ?1",
            params![series_id, frequency, task.due],
        )
        .map_err(database_error)?;
    }
    db.execute(
        "UPDATE todo_series SET usual_assignee_id = ?2 WHERE id = ?1",
        params![series_id, task.assignee],
    )
    .map_err(database_error)?;
    db.execute(
        "UPDATE todos SET title = ?2, description = NULLIF(?3, ''), assignee_id = ?4
         WHERE series_id = ?1 AND status = 'open'",
        params![series_id, title, task.description.trim(), task.assignee],
    )
    .map_err(database_error)?;
    catch_up(db, today)
}

pub(super) fn delete_repeat(db: &Connection, id: i64) -> Result<(), &'static str> {
    let series_id: i64 = db
        .query_row(
            "UPDATE todo_series SET retired = 1
             WHERE retired = 0 AND id = (
                SELECT series_id FROM todos WHERE id = ?1 AND status = 'open'
             ) RETURNING id",
            [id],
            |row| row.get(0),
        )
        .optional()
        .map_err(database_error)?
        .ok_or("This task has changed. Refresh and try again.")?;
    db.execute(
        "DELETE FROM todos WHERE series_id = ?1 AND status = 'open'",
        [series_id],
    )
    .map_err(database_error)?;
    db.execute(
        "DELETE FROM todo_series WHERE id = ?1 AND NOT EXISTS (
            SELECT 1 FROM todos WHERE series_id = ?1
        )",
        [series_id],
    )
    .map_err(database_error)?;
    Ok(())
}

pub(super) fn frequency(repeat: Repeat) -> Option<&'static str> {
    (repeat != Repeat::Once).then(|| repeat.value())
}

pub(super) fn next_date(
    frequency: &str,
    first: NaiveDate,
    current: NaiveDate,
) -> Option<NaiveDate> {
    let next = match frequency {
        "daily" => current.checked_add_days(Days::new(1)),
        "weekly" => current.checked_add_days(Days::new(7)),
        "monthly" => {
            let month = current.with_day(1)?.checked_add_months(Months::new(1))?;
            (1..=first.day()).rev().find_map(|day| month.with_day(day))
        }
        _ => None,
    };
    next.filter(|date| date.year() <= 9999)
}

pub(super) fn create_successor(db: &Connection, id: i64) -> Result<(), &'static str> {
    let schedule: Option<(String, String, String)> = db
        .query_row(
            "SELECT s.frequency, s.first_due, t.next_due FROM todos t
         JOIN todo_series s ON s.id = t.series_id
         WHERE t.id = ?1 AND t.next_due IS NOT NULL AND s.retired = 0",
            [id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(database_error)?;
    let Some((frequency, first, next)) = schedule else {
        return Ok(());
    };
    let parse = |date: &str| {
        date.parse::<NaiveDate>()
            .map_err(|_| "The repeat has an invalid date.")
    };
    let following =
        next_date(&frequency, parse(&first)?, parse(&next)?).map(|date| date.to_string());
    db.execute(
        "INSERT INTO todos (title, description, due, reporter_id, assignee_id, series_id, next_due)
         SELECT t.title, t.description, t.next_due, t.reporter_id, s.usual_assignee_id, t.series_id, ?2
         FROM todos t JOIN todo_series s ON s.id = t.series_id WHERE t.id = ?1
         ON CONFLICT (series_id, due) DO NOTHING",
        params![id, following],
    ).map_err(database_error)?;
    Ok(())
}

pub(super) fn catch_up(db: &Connection, today: &str) -> Result<(), &'static str> {
    let mut overdue = db
        .prepare(
            "SELECT id, series_id, due FROM todos
         WHERE status = 'open' AND next_due <= ?1 ORDER BY next_due, id LIMIT 1",
        )
        .map_err(database_error)?;
    let mut discard_older_miss = db
        .prepare("DELETE FROM todos WHERE status = 'failed' AND series_id = ?1 AND due < ?2")
        .map_err(database_error)?;
    let mut fail = db
        .prepare(
            "UPDATE todos AS missed SET status = 'failed', missed_on = next_due
             WHERE id = ?1 AND next_due > date(?2, '-7 days') AND NOT EXISTS (
                SELECT 1 FROM todos AS retained
                WHERE retained.status = 'failed' AND retained.series_id = missed.series_id
             )",
        )
        .map_err(database_error)?;
    let mut discard = db
        .prepare("DELETE FROM todos WHERE id = ?1")
        .map_err(database_error)?;
    while let Some((id, series_id, due)) = overdue
        .query_row([today], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, Option<i64>>(1)?,
                row.get::<_, String>(2)?,
            ))
        })
        .optional()
        .map_err(database_error)?
    {
        create_successor(db, id)?;
        discard_older_miss
            .execute(params![series_id, due])
            .map_err(database_error)?;
        if fail.execute(params![id, today]).map_err(database_error)? == 0 {
            discard.execute([id]).map_err(database_error)?;
        }
    }
    let expired = db
        .execute(
            "DELETE FROM todos WHERE status = 'failed' AND missed_on <= date(?1, '-7 days')",
            [today],
        )
        .map_err(database_error)?;
    if expired > 0 {
        db.execute(
            "DELETE FROM todo_series WHERE retired = 1 AND NOT EXISTS (
                SELECT 1 FROM todos WHERE series_id = todo_series.id
            )",
            [],
        )
        .map_err(database_error)?;
    }
    Ok(())
}
