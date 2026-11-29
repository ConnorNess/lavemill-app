use crate::accounts::database_error;
use crate::todos::{Change, Member, Recurrence, Repeat, Task, Tasks};
use chrono::{NaiveDate, Utc};
use rusqlite::{params, Connection, TransactionBehavior};

mod recurrence;

use recurrence::{catch_up, create_successor, delete_repeat, edit_repeat, frequency, next_date};

pub fn household_date() -> Result<NaiveDate, &'static str> {
    let zone = crate::household_time::time_zone()?;
    Ok(Utc::now().with_timezone(&zone).date_naive())
}

pub fn list(db: &mut Connection, today: NaiveDate) -> Result<Tasks, &'static str> {
    let transaction = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database_error)?;
    let today = today.to_string();
    catch_up(&transaction, &today)?;
    let tasks = read_tasks(&transaction, today, true)?;
    transaction.commit().map_err(database_error)?;
    Ok(tasks)
}

pub fn snapshot(db: &Connection, today: NaiveDate) -> Result<Tasks, &'static str> {
    read_tasks(db, today.to_string(), false)
}

fn read_tasks(
    db: &Connection,
    today: String,
    include_members: bool,
) -> Result<Tasks, &'static str> {
    let mut statement = db
        .prepare(
            "SELECT t.id, t.title, t.description, t.due, t.assignee_id,
                reporter.first_name || ' ' || reporter.last_name,
                assignee.first_name || ' ' || assignee.last_name, assignee.first_name, t.status,
                t.status = 'completed' AND COALESCE(s.retired, 0) = 0 AND (t.next_due IS NULL OR (
                    t.next_due > ?1 AND EXISTS (
                        SELECT 1 FROM todos successor
                        WHERE successor.series_id = t.series_id AND successor.due = t.next_due
                    )
                )), s.frequency, s.usual_assignee_id
         FROM todos t
         JOIN users reporter ON reporter.id = t.reporter_id
         LEFT JOIN users assignee ON assignee.id = t.assignee_id
         LEFT JOIN todo_series s ON s.id = t.series_id
         WHERE t.status <> 'failed' OR t.missed_on IS NULL OR t.missed_on > date(?1, '-7 days')
         ORDER BY t.due, t.id",
        )
        .map_err(database_error)?;
    let tasks = statement
        .query_map([&today], |row| {
            let frequency: Option<String> = row.get(10)?;
            let usual_assignee_id = row.get(11)?;
            Ok(Task {
                id: row.get(0)?,
                title: row.get(1)?,
                description: row.get(2)?,
                due: row.get(3)?,
                assignee_id: row.get(4)?,
                reporter: row.get(5)?,
                assignee: row.get(6)?,
                assignee_first_name: row.get(7)?,
                status: row.get(8)?,
                can_reopen: row.get(9)?,
                recurrence: frequency.map(|value| Recurrence {
                    frequency: Repeat::from_frequency(&value),
                    usual_assignee_id,
                }),
            })
        })
        .map_err(database_error)?
        .collect::<Result<_, _>>()
        .map_err(database_error)?;
    let mut members = Vec::new();
    if include_members {
        let mut statement = db
            .prepare("SELECT id, first_name FROM users ORDER BY first_name, last_name, username")
            .map_err(database_error)?;
        for member in statement
            .query_map([], |row| {
                Ok(Member {
                    id: row.get(0)?,
                    name: row.get(1)?,
                })
            })
            .map_err(database_error)?
        {
            members.push(member.map_err(database_error)?);
        }
    }
    Ok(Tasks {
        today,
        tasks,
        members,
    })
}

pub fn apply(
    db: &mut Connection,
    today: NaiveDate,
    actor: i64,
    change: Change,
) -> Result<(), &'static str> {
    let mut transaction = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database_error)?;
    let today = today.to_string();
    catch_up(&transaction, &today)?;
    let savepoint = transaction.savepoint().map_err(database_error)?;
    let result = apply_change(&savepoint, &today, actor, change);
    if result.is_ok() {
        savepoint.commit().map_err(database_error)?;
    } else {
        savepoint.finish().map_err(database_error)?;
    }
    transaction.commit().map_err(database_error)?;
    result
}

fn apply_change(
    db: &Connection,
    today: &str,
    actor: i64,
    change: Change,
) -> Result<(), &'static str> {
    let changed = match change {
        Change::Create {
            title,
            description,
            due,
            assignee,
            repeat,
        } => {
            return create_task(
                db,
                today,
                actor,
                NewTask {
                    title,
                    description,
                    due,
                    assignee,
                    repeat,
                },
            );
        }
        Change::EditRepeat {
            id,
            title,
            description,
            due,
            assignee,
            repeat,
        } => {
            return edit_repeat(
                db,
                today,
                id,
                NewTask {
                    title,
                    description,
                    due,
                    assignee,
                    repeat,
                },
            );
        }
        Change::DeleteRepeat { id } => return delete_repeat(db, id),
        Change::Rename { id, title } => db.execute(
            "UPDATE todos SET title = ?2
             WHERE id = ?1 AND status = 'open' AND series_id IS NULL",
            params![id, validate_title(&title)?],
        ),
        Change::Describe { id, description } => db.execute(
            "UPDATE todos SET description = NULLIF(?2, '') WHERE id = ?1 AND status = 'open'",
            params![id, description.trim()],
        ),
        Change::Assign { id, assignee } => {
            validate_assignee(db, assignee)?;
            db.execute(
                "UPDATE todos SET assignee_id = ?2 WHERE id = ?1 AND status = 'open'",
                params![id, assignee],
            )
        }
        Change::Complete { id } => return complete_task(db, actor, id),
        Change::Reopen { id } => db.execute(
            "UPDATE todos AS t SET status = 'open', assignee_id = previous_assignee_id,
                previous_assignee_id = NULL, completed_by = NULL, completed_at = NULL
             WHERE id = ?1 AND status = 'completed'
             AND NOT EXISTS (SELECT 1 FROM todo_series WHERE id = t.series_id AND retired = 1)
             AND (next_due IS NULL OR (
                next_due > ?2 AND EXISTS (
                    SELECT 1 FROM todos successor
                    WHERE successor.series_id = t.series_id AND successor.due = t.next_due
                )
             ))",
            params![id, today],
        ),
    }
    .map_err(database_error)?;
    ensure_task_changed(changed)
}

struct NewTask {
    title: String,
    description: String,
    due: String,
    assignee: Option<i64>,
    repeat: Repeat,
}

fn create_task(
    db: &Connection,
    today: &str,
    actor: i64,
    task: NewTask,
) -> Result<(), &'static str> {
    let NewTask {
        title,
        description,
        due,
        assignee,
        repeat,
    } = task;
    let title = validate_title(&title)?;
    let date = validate_due(&due)?;
    validate_assignee(db, assignee)?;
    let (series, next_due) = if let Some(frequency) = frequency(repeat) {
        let next_due = next_date(frequency, date, date)
            .ok_or("Choose an earlier first due date for this repeat.")?;
        let series = db
            .query_row(
                "INSERT INTO todo_series (frequency, first_due, usual_assignee_id)
             VALUES (?1, ?2, ?3) RETURNING id",
                params![frequency, due, assignee],
                |row| row.get::<_, i64>(0),
            )
            .map_err(database_error)?;
        (Some(series), Some(next_due.to_string()))
    } else {
        (None, None)
    };
    db.execute(
        "INSERT INTO todos (title, description, due, reporter_id, assignee_id, series_id, next_due)
         VALUES (?1, NULLIF(?2, ''), ?3, ?4, ?5, ?6, ?7)",
        params![
            title,
            description.trim(),
            due,
            actor,
            assignee,
            series,
            next_due
        ],
    )
    .map_err(database_error)?;
    catch_up(db, today)
}

fn validate_due(due: &str) -> Result<NaiveDate, &'static str> {
    let date = due
        .parse::<NaiveDate>()
        .map_err(|_| "Choose a valid due date.")?;
    if due.len() != 10 || due.starts_with("0000") || date.to_string() != due {
        return Err("Choose a valid due date.");
    }
    Ok(date)
}

fn validate_title(title: &str) -> Result<&str, &'static str> {
    let title = title.trim();
    if title.is_empty() {
        return Err("Enter a task title.");
    }
    Ok(title)
}

fn complete_task(db: &Connection, actor: i64, id: i64) -> Result<(), &'static str> {
    let changed = db
        .execute(
            "UPDATE todos SET
                 previous_assignee_id = assignee_id, assignee_id = ?2,
                 completed_by = ?2, completed_at = unixepoch(), status = 'completed'
             WHERE id = ?1 AND status = 'open'",
            params![id, actor],
        )
        .map_err(database_error)?;
    if changed == 0 {
        let already_complete = db
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM todos WHERE id = ?1 AND status = 'completed')",
                [id],
                |row| row.get::<_, bool>(0),
            )
            .map_err(database_error)?;
        return ensure_task_changed(usize::from(already_complete));
    }
    create_successor(db, id)
}

fn ensure_task_changed(changed: usize) -> Result<(), &'static str> {
    if changed == 0 {
        return Err("This task has changed. Refresh and try again.");
    }
    Ok(())
}

fn validate_assignee(db: &Connection, assignee: Option<i64>) -> Result<(), &'static str> {
    let exists: bool = db
        .query_row(
            "SELECT ?1 IS NULL OR EXISTS (SELECT 1 FROM users WHERE id = ?1)",
            [assignee],
            |row| row.get(0),
        )
        .map_err(database_error)?;
    if !exists {
        return Err("Choose a household member or leave the task unassigned.");
    }
    Ok(())
}

#[cfg(test)]
mod tests;
