//! Unverified community submissions; never resolves or connects to submitted addresses.
use super::{authorized, client_ip, failure, store};
use crate::web::HubState;
use axum::{
    Json,
    extract::{FromRequest, Path, Query, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    net::{IpAddr, SocketAddr},
    sync::Arc,
};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Submission {
    name: String,
    address: String,
    description: String,
}
#[derive(Serialize, sqlx::FromRow)]
struct Listing {
    id: String,
    name: String,
    address: String,
    description: String,
    owner_id: String,
    created_at: i64,
}
#[derive(Deserialize)]
pub(super) struct Page {
    after: Option<String>,
}
fn text(value: &str, max: usize, empty: bool) -> Option<String> {
    if value.chars().any(|c| c.is_control() || matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')) { return None; }
    let value = value.trim();
    ((empty || !value.is_empty()) && value.chars().count() <= max).then(|| value.to_owned())
}
fn public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, c, _] = ip.octets();
            !ip.is_private()
                && !ip.is_loopback()
                && !ip.is_link_local()
                && !ip.is_multicast()
                && a != 0
                && a < 240
                && !(a == 100 && (64..=127).contains(&b))
                && !(a == 192 && (b == 0 || (b == 88 && c == 99)))
                && !(a == 198 && (b == 18 || b == 19 || (b == 51 && c == 100)))
                && !(a == 203 && b == 0 && c == 113)
        }
        IpAddr::V6(ip) => ip
            .to_ipv4_mapped()
            .map(|v| public_ip(IpAddr::V4(v)))
            .unwrap_or_else(|| {
                let segments = ip.segments();
                (segments[0] & 0xe000) == 0x2000
                    && !(segments[0] == 0x2001 && segments[1] < 0x200)
                    && !(segments[0] == 0x2001 && segments[1] == 0xdb8)
            }),
    }
}
fn address(value: &str) -> Option<String> {
    if value.len() > 260
        || value
            .bytes()
            .any(|b| b.is_ascii_whitespace() || b.is_ascii_control())
    {
        return None;
    }
    if let Ok(mut socket) = value.parse::<SocketAddr>() {
        if let IpAddr::V6(ip) = socket.ip()
            && let Some(ip) = ip.to_ipv4_mapped()
        {
            socket.set_ip(IpAddr::V4(ip));
        }
        return (socket.port() != 0 && public_ip(socket.ip())).then(|| socket.to_string());
    }
    let (host, port) = value.rsplit_once(':')?;
    let port: u16 = port.parse().ok()?;
    let host = host.strip_suffix('.').unwrap_or(host).to_ascii_lowercase();
    if port == 0 || host.len() > 253 || !host.contains('.') || host.parse::<IpAddr>().is_ok() {
        return None;
    }
    if !host.split('.').all(|part| {
        !part.is_empty()
            && part.len() <= 63
            && part.as_bytes()[0].is_ascii_alphanumeric()
            && part.as_bytes()[part.len() - 1].is_ascii_alphanumeric()
            && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    }) {
        return None;
    }
    let tld = host.rsplit('.').next()?;
    if !tld.bytes().any(|b| b.is_ascii_alphabetic())
        || matches!(
            tld,
            "localhost" | "local" | "internal" | "test" | "invalid" | "example" | "onion"
        )
    {
        return None;
    }
    Some(format!("{host}:{port}"))
}
pub(super) async fn list(
    State(state): State<Arc<HubState>>,
    headers: HeaderMap,
    page: Result<Query<Page>, axum::extract::rejection::QueryRejection>,
) -> Response {
    if !state.auth.allow_directory_read(&client_ip(&headers)) {
        return failure(StatusCode::TOO_MANY_REQUESTS, "try_later");
    }
    let Ok(Query(page)) = page else {
        return failure(StatusCode::BAD_REQUEST, "invalid_request");
    };
    if page
        .after
        .as_ref()
        .is_some_and(|id| Uuid::parse_str(id).is_err())
    {
        return failure(StatusCode::BAD_REQUEST, "invalid_request");
    }
    match sqlx::query_as::<_, Listing>(
        "SELECT * FROM community_servers WHERE id > ? ORDER BY id LIMIT 100",
    )
    .bind(page.after.unwrap_or_default())
    .fetch_all(&state.auth.pool)
    .await
    {
        Ok(servers) => Json(json!({"servers":servers})).into_response(),
        Err(_) => failure(StatusCode::SERVICE_UNAVAILABLE, "try_later"),
    }
}
pub(super) async fn create(State(state): State<Arc<HubState>>, request: Request) -> Response {
    let user = match authorized(&state, request.headers()).await {
        Ok((user, _)) => user,
        Err(response) => return *response,
    };
    if !state
        .auth
        .allow_directory(&user.user_id, &client_ip(request.headers()))
    {
        return failure(StatusCode::TOO_MANY_REQUESTS, "try_later");
    }
    let body = match Json::<Submission>::from_request(request, &state).await {
        Ok(Json(body)) => body,
        Err(e) => {
            return failure(
                if e.status() == StatusCode::PAYLOAD_TOO_LARGE {
                    e.status()
                } else {
                    StatusCode::BAD_REQUEST
                },
                "invalid_request",
            );
        }
    };
    let (Some(name), Some(address), Some(description)) = (
        text(&body.name, 80, false),
        address(&body.address),
        text(&body.description, 500, true),
    ) else {
        return failure(StatusCode::UNPROCESSABLE_ENTITY, "invalid_server");
    };
    let id = Uuid::new_v4().to_string();
    // The conditional INSERT makes the account cap atomic with concurrent submissions.
    let result = sqlx::query_as::<_, Listing>("INSERT INTO community_servers(id,name,address,description,owner_id,created_at) SELECT ?,?,?,?,?,? WHERE (SELECT COUNT(*) FROM community_servers WHERE owner_id=?) < 10 RETURNING *")
        .bind(id).bind(name).bind(address).bind(description).bind(&user.user_id).bind(store::now()).bind(&user.user_id).fetch_optional(&state.auth.pool).await;
    match result {
        Ok(Some(server)) => (StatusCode::CREATED, Json(json!({"server":server}))).into_response(),
        Ok(None) => failure(StatusCode::CONFLICT, "listing_limit"),
        Err(sqlx::Error::Database(e)) if e.is_unique_violation() => {
            failure(StatusCode::CONFLICT, "address_taken")
        }
        Err(_) => failure(StatusCode::SERVICE_UNAVAILABLE, "try_later"),
    }
}
pub(super) async fn remove(
    State(state): State<Arc<HubState>>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Response {
    let user = match authorized(&state, &headers).await {
        Ok((user, _)) => user,
        Err(response) => return *response,
    };
    if !state
        .auth
        .allow_directory(&user.user_id, &client_ip(&headers))
    {
        return failure(StatusCode::TOO_MANY_REQUESTS, "try_later");
    }
    match sqlx::query("DELETE FROM community_servers WHERE id=? AND owner_id=?")
        .bind(id)
        .bind(user.user_id)
        .execute(&state.auth.pool)
        .await
    {
        Ok(result) if result.rows_affected() == 1 => StatusCode::NO_CONTENT.into_response(),
        Ok(_) => failure(StatusCode::NOT_FOUND, "server_not_found"),
        Err(_) => failure(StatusCode::SERVICE_UNAVAILABLE, "try_later"),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn normalizes_addresses_and_rejects_unsafe_inputs() {
        assert_eq!(
            address("VOICE.Example.COM.:07600"),
            Some("voice.example.com:7600".into())
        );
        assert_eq!(address("8.8.8.8:7600"), Some("8.8.8.8:7600".into()));
        assert_eq!(address("[::ffff:8.8.8.8]:7600"), address("8.8.8.8:7600"));
        for bad in [
            "127.0.0.1:7600",
            "10.1.1.1:7600",
            "[::1]:7600",
            "[::ffff:127.0.0.1]:7600",
            "voice.local:7600",
            "foo:7600",
            "foo.com:0",
            "foo.com:65536",
            "https://foo.com:7600",
            "x@foo.com:7600",
            "foo.com/path:7600",
            "foo.com:7600\n",
            "1.2.3.999:7600",
        ] {
            assert_eq!(address(bad), None, "{bad}");
        }
        assert_eq!(text("line\nbreak", 80, false), None);
        assert_eq!(text(&"x".repeat(81), 80, false), None);
    }
}
