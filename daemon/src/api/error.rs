use axum::{http::StatusCode, response::IntoResponse, Json};
use serde::Serialize;

use crate::surfaces::problems::WriteRefused;

#[derive(Serialize)]
struct ErrorResponse {
    error: String,
}

pub struct ApiError {
    pub status: StatusCode,
    pub message: String,
}

impl ApiError {
    pub fn bad_request(message: String) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            message,
        }
    }
    pub fn not_found(resource: &str) -> Self {
        Self {
            status: StatusCode::NOT_FOUND,
            message: format!("{resource} was not found"),
        }
    }
    pub fn internal(error: anyhow::Error) -> Self {
        Self {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            message: error.to_string(),
        }
    }
    pub fn saving(error: anyhow::Error) -> Self {
        match error.downcast::<WriteRefused>() {
            Ok(refused) => refused.into(),
            Err(error) => Self::internal(error),
        }
    }
}

impl From<WriteRefused> for ApiError {
    fn from(refused: WriteRefused) -> Self {
        Self {
            status: StatusCode::CONFLICT,
            message: refused.to_string(),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> axum::response::Response {
        (
            self.status,
            Json(ErrorResponse {
                error: self.message,
            }),
        )
            .into_response()
    }
}
