use crate::domain::Id;
use crate::domain::board::Board;
use sqlx::PgPool;
use sqlx::Row;
pub struct BoardService<'a> {
    pool: &'a PgPool,
}

#[derive(Debug, thiserror::Error)]
pub enum BoardError {
    #[error("board not found")]
    BoardNotFound,
    #[error("repo not found")]
    RepoNotFound,
    #[error("invalid board name")]
    InvalidName,
    #[error("board name conflict")]
    NameConflict,
    #[error(transparent)]
    Database(#[from] sqlx::Error),
}

impl<'a> BoardService<'a> {
    pub fn new(pool: &'a PgPool) -> Self {
        Self { pool }
    }

    pub async fn list_boards(&self) -> Result<Vec<Board>, BoardError> {
        let rows = sqlx::query(
            r#"
            SELECT id, name, slug, created_at, review_cap, review_cap_counts_in_review, default_repo_id
            FROM boards
            ORDER BY created_at ASC
            "#,
        )
        .fetch_all(self.pool)
        .await?;

        Ok(rows.iter().map(row_to_board).collect())
    }

    pub async fn create_board(&self, name: &str) -> Result<Board, BoardError> {
        let id = Id::new();
        let slug = slugify(name);
        let row = sqlx::query(
            r#"
            INSERT INTO boards (id, name, slug)
            VALUES ($1, $2, $3)
            RETURNING id, name, slug, created_at, review_cap, review_cap_counts_in_review, default_repo_id
            "#,
        )
        .bind(id)
        .bind(name)
        .bind(&slug)
        .fetch_one(self.pool)
        .await?;

        Ok(row_to_board(&row))
    }

    pub async fn get_board(&self, board_id: Id) -> Result<Board, BoardError> {
        let row = sqlx::query(
            r#"
            SELECT id, name, slug, created_at, review_cap, review_cap_counts_in_review, default_repo_id
            FROM boards
            WHERE id = $1
            "#,
        )
        .bind(board_id)
        .fetch_optional(self.pool)
        .await?
        .ok_or(BoardError::BoardNotFound)?;

        Ok(row_to_board(&row))
    }

    pub async fn update_board(
        &self,
        board_id: Id,
        name: Option<&str>,
        default_repo_id: Option<Option<Id>>,
    ) -> Result<Board, BoardError> {
        let current = self.get_board(board_id).await?;
        let (name, slug) = if let Some(provided) = name {
            let trimmed = provided.trim();
            if trimmed.is_empty() {
                return Err(BoardError::InvalidName);
            }
            let slug = slugify(trimmed);
            if slug.is_empty() {
                return Err(BoardError::InvalidName);
            }
            (trimmed.to_string(), slug)
        } else {
            (current.name.clone(), slugify(&current.name))
        };
        let default_repo_id = match default_repo_id {
            None => current.default_repo_id,
            Some(None) => None,
            Some(Some(repo_id)) => {
                self.ensure_repo_exists(repo_id).await?;
                Some(repo_id)
            }
        };

        let row = sqlx::query(
            r#"
            UPDATE boards
            SET name = $2, slug = $3, default_repo_id = $4
            WHERE id = $1
            RETURNING id, name, slug, created_at, review_cap, review_cap_counts_in_review, default_repo_id
            "#,
        )
        .bind(board_id)
        .bind(&name)
        .bind(&slug)
        .bind(default_repo_id)
        .fetch_optional(self.pool)
        .await
        .map_err(map_board_write_error)?
        .ok_or(BoardError::BoardNotFound)?;

        Ok(row_to_board(&row))
    }

    async fn ensure_repo_exists(&self, repo_id: Id) -> Result<(), BoardError> {
        let exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM repos WHERE id = $1)")
            .bind(repo_id)
            .fetch_one(self.pool)
            .await?;
        if exists {
            Ok(())
        } else {
            Err(BoardError::RepoNotFound)
        }
    }
}

fn map_board_write_error(err: sqlx::Error) -> BoardError {
    if let sqlx::Error::Database(db_err) = &err {
        if let Some("boards_slug_key" | "projects_slug_key") = db_err.constraint() {
            return BoardError::NameConflict;
        }
        // Repo deleted between the existence check and the write stays a 4xx.
        if db_err.constraint() == Some("boards_default_repo_id_fkey")
            || db_err.code().as_deref() == Some("23503")
        {
            return BoardError::RepoNotFound;
        }
    }
    BoardError::Database(err)
}

fn row_to_board(row: &sqlx::postgres::PgRow) -> Board {
    Board {
        id: row.get("id"),
        name: row.get("name"),
        slug: row.get("slug"),
        created_at: row.get("created_at"),
        review_cap: row.get("review_cap"),
        count_in_review: row.get("review_cap_counts_in_review"),
        default_repo_id: row.get("default_repo_id"),
    }
}

pub fn slugify(name: &str) -> String {
    name.to_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c
            } else if c.is_whitespace() {
                '-'
            } else {
                '\0'
            }
        })
        .filter(|c| *c != '\0')
        .collect::<String>()
        .trim_matches('-')
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugify_normalizes_name() {
        assert_eq!(slugify("Coppice Demo"), "coppice-demo");
        assert_eq!(slugify("Hello World!"), "hello-world");
        assert_eq!(slugify("foo-bar"), "foobar");
        assert_eq!(slugify("!!!"), "");
        assert_eq!(slugify("日本語"), "");
    }
}
