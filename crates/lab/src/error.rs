//! Une demande qui n'aboutit pas.

use std::io;

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};

use crate::api::Refusal;

/// Un code HTTP qui dit de quelle sorte, et une phrase à montrer telle quelle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiError {
    pub status: StatusCode,
    pub message: String,
}

impl ApiError {
    pub fn new(status: StatusCode, message: impl Into<String>) -> Self {
        Self { status, message: message.into() }
    }

    /// Ce qui est demandé n'existe pas.
    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(StatusCode::NOT_FOUND, message)
    }

    /// Rien à redire à la demande, mais elle ne peut pas être faite maintenant.
    pub fn conflict(message: impl Into<String>) -> Self {
        Self::new(StatusCode::CONFLICT, message)
    }

    /// La demande elle-même ne va pas.
    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new(StatusCode::UNPROCESSABLE_ENTITY, message)
    }

    /// Le labo n'a pas pu : le disque, un défaut du programme.
    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, message)
    }
}

/// Pourquoi le disque a refusé, à mettre au milieu d'une phrase. Le système, lui, le dit en anglais.
pub fn reason(error: &io::Error) -> String {
    match error.kind() {
        io::ErrorKind::PermissionDenied => "le dossier est protégé".into(),
        io::ErrorKind::ReadOnlyFilesystem => "le disque est en lecture seule".into(),
        io::ErrorKind::StorageFull => "le disque est plein".into(),
        io::ErrorKind::QuotaExceeded => "ta place sur ce disque est épuisée".into(),
        _ => error.to_string(),
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.status, Json(Refusal { message: self.message })).into_response()
    }
}
