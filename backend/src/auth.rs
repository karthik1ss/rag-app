use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use chrono::{Duration, Utc};
use jsonwebtoken::{DecodingKey, EncodingKey, Header, Validation, decode, encode};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::{AppError, AppResult};
use crate::state::AppState;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Claims {
    pub sub: String,
    pub email: String,
    pub name: String,
    pub exp: usize,
}

#[derive(Debug, Clone)]
pub struct AuthUser {
    pub id: Uuid,
    pub email: String,
    pub name: String,
}

pub fn issue_token(secret: &str, user_id: Uuid, email: &str, name: &str) -> AppResult<String> {
    let claims = Claims {
        sub: user_id.to_string(),
        email: email.to_string(),
        name: name.to_string(),
        exp: (Utc::now() + Duration::days(7)).timestamp() as usize,
    };
    let key = EncodingKey::from_secret(secret.as_bytes()).map_err(|e| AppError::Anyhow(e.into()))?;
    encode(&Header::default(), &claims, &key).map_err(|e| AppError::Anyhow(e.into()))
}

pub fn verify_token(secret: &str, token: &str) -> AppResult<Claims> {
    let key = DecodingKey::from_secret(secret.as_bytes()).map_err(|e| AppError::Anyhow(e.into()))?;
    decode::<Claims>(
        token,
        &key,
        &Validation::default(),
    )
    .map(|data| data.claims)
    .map_err(|_| AppError::Unauthorized("invalid or expired token".into()))
}

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let header = parts
            .headers
            .get(axum::http::header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .ok_or_else(|| AppError::Unauthorized("missing authorization header".into()))?;
        let token = header
            .strip_prefix("Bearer ")
            .ok_or_else(|| AppError::Unauthorized("expected bearer token".into()))?;
        let claims = verify_token(&state.config.auth_secret, token)?;
        let id = Uuid::parse_str(&claims.sub)
            .map_err(|_| AppError::Unauthorized("invalid token subject".into()))?;
        Ok(AuthUser {
            id,
            email: claims.email,
            name: claims.name,
        })
    }
}
