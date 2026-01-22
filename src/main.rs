//! # Type-Driven API Builder
//!
//! This project demonstrates how Rust's type system enables building
//! robust, self-documenting APIs where invalid states are impossible
//! to represent at compile time.

use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::IntoResponse,
    routing::get,
    Json, Router,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tokio::sync::RwLock;

// ============================================================================
// PATTERN 1: Newtype Pattern - Type-safe domain primitives
// ============================================================================

/// A validated user ID that can only be created through validation.
/// This prevents mixing up IDs from different domains (e.g., user vs order).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct UserId(u64);

impl UserId {
    pub fn new(id: u64) -> Option<Self> {
        if id > 0 {
            Some(Self(id))
        } else {
            None
        }
    }

    pub fn as_u64(&self) -> u64 {
        self.0
    }
}

/// Email address that's validated at construction time.
/// Once created, it's guaranteed to be in valid format.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Email(String);

impl Email {
    pub fn new(email: impl Into<String>) -> Result<Self, ValidationError> {
        let email = email.into();
        if email.contains('@') && email.len() > 3 {
            Ok(Self(email))
        } else {
            Err(ValidationError::InvalidEmail)
        }
    }
}

// ============================================================================
// PATTERN 2: Type-safe Error Handling
// ============================================================================

#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("User not found: {0:?}")]
    UserNotFound(UserId),

    #[error("Validation failed: {0}")]
    Validation(#[from] ValidationError),
}

#[derive(Debug, thiserror::Error)]
pub enum ValidationError {
    #[error("Invalid email format")]
    InvalidEmail,

    #[error("Name cannot be empty")]
    EmptyName,
}

impl IntoResponse for ApiError {
    fn into_response(self) -> axum::response::Response {
        let (status, message) = match &self {
            ApiError::UserNotFound(_) => (StatusCode::NOT_FOUND, self.to_string()),
            ApiError::Validation(_) => (StatusCode::BAD_REQUEST, self.to_string()),
        };

        (status, Json(serde_json::json!({ "error": message }))).into_response()
    }
}

// ============================================================================
// PATTERN 3: Request/Response Types with Validation
// ============================================================================

/// Request to create a user - raw input from client
#[derive(Debug, Deserialize)]
pub struct CreateUserRequest {
    name: String,
    email: String,
}

/// Validated user data ready for processing
pub struct ValidatedCreateUser {
    name: String,
    email: Email,
}

impl CreateUserRequest {
    /// Convert raw request into validated domain types.
    /// This is the boundary where we go from "stringly typed" to "strongly typed".
    pub fn validate(self) -> Result<ValidatedCreateUser, ValidationError> {
        if self.name.is_empty() {
            return Err(ValidationError::EmptyName);
        }

        Ok(ValidatedCreateUser {
            name: self.name,
            email: Email::new(self.email)?,
        })
    }
}

/// User entity stored in our system
#[derive(Debug, Clone, Serialize)]
pub struct User {
    id: UserId,
    name: String,
    email: Email,
}

// ============================================================================
// PATTERN 4: Type-safe State Management
// ============================================================================

/// Application state with thread-safe user storage
#[derive(Clone)]
pub struct AppState {
    users: Arc<RwLock<Vec<User>>>,
    next_id: Arc<RwLock<u64>>,
}

impl AppState {
    pub fn new() -> Self {
        Self {
            users: Arc::new(RwLock::new(Vec::new())),
            next_id: Arc::new(RwLock::new(1)),
        }
    }
}

// ============================================================================
// API Handlers - Type system ensures correctness
// ============================================================================

async fn create_user(
    State(state): State<AppState>,
    Json(request): Json<CreateUserRequest>,
) -> Result<Json<User>, ApiError> {
    // Validate at the boundary
    let validated = request.validate()?;

    let mut next_id = state.next_id.write().await;
    let user_id = UserId::new(*next_id).expect("ID should be valid");
    *next_id += 1;

    let user = User {
        id: user_id,
        name: validated.name,
        email: validated.email,
    };

    state.users.write().await.push(user.clone());
    Ok(Json(user))
}

async fn get_user(
    State(state): State<AppState>,
    Path(id): Path<u64>,
) -> Result<Json<User>, ApiError> {
    let user_id = UserId::new(id).ok_or(ApiError::Validation(ValidationError::EmptyName))?;

    let users = state.users.read().await;
    users
        .iter()
        .find(|u| u.id == user_id)
        .cloned()
        .map(Json)
        .ok_or(ApiError::UserNotFound(user_id))
}

async fn list_users(State(state): State<AppState>) -> Json<Vec<User>> {
    Json(state.users.read().await.clone())
}

// ============================================================================
// Application Entry Point
// ============================================================================

#[tokio::main]
async fn main() {
    let state = AppState::new();

    let app = Router::new()
        .route("/users", get(list_users).post(create_user))
        .route("/users/:id", get(get_user))
        .with_state(state);

    println!("🦀 Type-driven API running on http://localhost:3000");
    println!();
    println!("Try these endpoints:");
    println!("  POST /users          - Create a user");
    println!("  GET  /users          - List all users");
    println!("  GET  /users/:id      - Get a specific user");

    let listener = tokio::net::TcpListener::bind("0.0.0.0:3000").await.unwrap();
    axum::serve(listener, app).await.unwrap();
}
