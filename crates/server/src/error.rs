//! The one error type of the API: a status and a message safe to show.

use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
};

#[derive(Debug)]
pub struct Error(pub StatusCode, pub &'static str);
pub type Result<T> = std::result::Result<T, Error>;

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        (self.0, self.1).into_response()
    }
}

pub fn internal(error: impl std::fmt::Display) -> Error {
    eprintln!("internal error: {error}");
    Error(StatusCode::INTERNAL_SERVER_ERROR, "erro interno")
}

impl From<sqlx::Error> for Error {
    fn from(error: sqlx::Error) -> Self {
        internal(error)
    }
}
