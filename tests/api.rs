//! Endpoint tests against a mock server, using the request and response
//! examples from the SMSMAX API v1 reference.

use std::time::Duration;

use serde_json::{Value, json};
use smsmax::messages::{
    FailureCode, MAX_NUMBERS, RecipientQuery, RecipientStatus, RejectReason, SendMessage,
    SendStatus,
};
use smsmax::otp::{OtpChannel, OtpQuery, OtpStatus, SendOtp, VerifyReason};
use smsmax::{Client, Error, ErrorCode, PlatformState};
use wiremock::matchers::{
    any, body_json, header, header_exists, method, path, query_param, query_param_is_missing,
};
use wiremock::{Mock, MockServer, ResponseTemplate};

const KEY: &str = "sk_live_testkey";
const SEND_ID: &str = "e6f36696-97ab-4da7-89ae-dd2420c9ef2b";
const OTP_ID: &str = "6ad9f285-603d-4338-8aaf-cd9d034a2b4c";

async fn setup() -> (MockServer, Client) {
    let server = MockServer::start().await;
    let client = Client::builder(KEY)
        .base_url(format!("{}/v1/", server.uri()))
        .build()
        .unwrap();
    (server, client)
}

/// Answers every request with `status` and `body`.
async fn answer(server: &MockServer, status: u16, body: Value) {
    Mock::given(any())
        .respond_with(ResponseTemplate::new(status).set_body_json(body))
        .mount(server)
        .await;
}

fn hello() -> SendMessage {
    SendMessage::new("Hello").to("0812345678")
}

fn otp_json(status: &str) -> Value {
    json!({
        "id": OTP_ID,
        "destination": "+66812345678",
        "sender": "SMSOTP",
        "reference": "K7Q2PX",
        "status": status,
        "channel": "API",
        "template": "รหัสยืนยัน {code} (อ้างอิง {ref}) ใช้ได้ 5 นาที",
        "codeLength": 6,
        "refLength": 6,
        "segments": 1,
        "credits": 1,
        "expiresAt": "2026-10-12T14:49:09.926Z",
        "verifyAttempts": 0,
        "verifiedAt": null,
        "createdAt": "2026-10-12T14:44:09.778Z"
    })
}

fn assert_validation<T: std::fmt::Debug>(result: smsmax::Result<T>, expected_field: &str) {
    match result {
        Err(Error::Validation { field, .. }) => assert_eq!(field, expected_field),
        other => panic!("expected a validation error on {expected_field}, got {other:?}"),
    }
}

// --- messages ---------------------------------------------------------------

#[tokio::test]
async fn send_matches_the_documented_example() {
    let (server, client) = setup().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .and(header("authorization", "Bearer sk_live_testkey"))
        .and(header("idempotency-key", "order-1234"))
        .and(header("content-type", "application/json"))
        .and(body_json(json!({
            "to": ["0812345678", "+66898765432", "021234567"],
            "message": "Your order #1234 has shipped.",
            "reference": "order-1234"
        })))
        .respond_with(ResponseTemplate::new(202).set_body_json(json!({
            "data": {
                "id": SEND_ID,
                "status": "queued",
                "accepted": 2,
                "creditsReserved": 2,
                "suppressed": { "duplicates": 0, "blacklisted": 0, "optedOut": 0 },
                "rejected": [{ "to": "021234567", "reason": "NOT_THAI_MOBILE" }]
            }
        })))
        .expect(1)
        .mount(&server)
        .await;

    let sent = client
        .messages()
        .send(
            "order-1234",
            &SendMessage::new("Your order #1234 has shipped.")
                .to("0812345678")
                .to_many(["+66898765432", "021234567"])
                .reference("order-1234"),
        )
        .await
        .unwrap();

    assert_eq!(sent.id, SEND_ID);
    assert_eq!(sent.status, SendStatus::Queued);
    assert_eq!(sent.accepted, 2);
    assert_eq!(sent.credits_reserved, Some(2));
    assert_eq!(sent.suppressed.unwrap().opted_out, 0);
    assert_eq!(sent.rejected[0].to, "021234567");
    assert_eq!(sent.rejected[0].reason, RejectReason::NotThaiMobile);
}

#[tokio::test]
async fn send_preparing_has_no_credits_yet_and_reference_is_left_out() {
    let (server, client) = setup().await;
    Mock::given(method("POST"))
        .and(body_json(
            json!({ "to": ["0812345678"], "message": "Hello" }),
        ))
        .respond_with(ResponseTemplate::new(202).set_body_json(json!({
            "data": {
                "id": SEND_ID, "status": "preparing", "accepted": 1500,
                "creditsReserved": null, "suppressed": null, "rejected": []
            }
        })))
        .expect(1)
        .mount(&server)
        .await;

    let sent = client.messages().send("k", &hello()).await.unwrap();
    assert_eq!(sent.status, SendStatus::Preparing);
    assert_eq!(sent.credits_reserved, None);
    assert_eq!(sent.suppressed, None);
}

#[tokio::test]
async fn send_refuses_broken_limits_without_a_network_call() {
    let (server, client) = setup().await;
    Mock::given(any())
        .respond_with(ResponseTemplate::new(500))
        .expect(0)
        .mount(&server)
        .await;
    let messages = client.messages();
    let to = |text: String| SendMessage::new(text).to("0812345678");

    for key in ["", "  ", " k", "k ", "คำสั่งซื้อ", "a\nb", &"k".repeat(201)] {
        assert_validation(messages.send(key, &hello()).await, "Idempotency-Key");
    }
    assert_validation(messages.send("k", &SendMessage::new("Hello")).await, "to");
    assert_validation(messages.send("k", &to(" ".into())).await, "message");
    assert_validation(messages.send("k", &to("ก".repeat(121))).await, "message");
    // An emoji counts as two characters.
    assert_validation(messages.send("k", &to("😀".repeat(61))).await, "message");
    assert_validation(
        messages.send("k", &to("Hi {{name}}".into())).await,
        "message",
    );
    assert_validation(
        messages
            .send("k", &hello().reference("r".repeat(161)))
            .await,
        "reference",
    );
}

#[test]
fn limits_are_inclusive() {
    let to = |text: String| SendMessage::new(text).to("0812345678");
    to("ก".repeat(120)).validate().unwrap();
    to(format!("  {}  ", "a".repeat(120))).validate().unwrap();
    to("😀".repeat(60)).validate().unwrap();
    to("{code} }} {{".into()).validate().unwrap();
    hello().reference("ก".repeat(160)).validate().unwrap();

    let full = SendMessage::new("Hello").to_many(vec!["0812345678"; MAX_NUMBERS]);
    full.validate().unwrap();
    assert_validation(full.to("0812345678").validate(), "to");
}

#[tokio::test]
async fn find_by_reference() {
    let (server, client) = setup().await;
    Mock::given(method("GET"))
        .and(path("/v1/messages"))
        .and(query_param("reference", "order 1&2"))
        .and(query_param("limit", "5"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": [{
                "id": SEND_ID, "code": "CMP-000002", "status": "running",
                "recipients": 2, "createdAt": "2026-10-12T14:44:00.986Z"
            }]
        })))
        .expect(1)
        .mount(&server)
        .await;

    let found = client.messages().find("order 1&2", Some(5)).await.unwrap();
    assert_eq!(found[0].code, "CMP-000002");
    assert_eq!(found[0].status, SendStatus::Running);

    assert_validation(client.messages().find("", None).await, "reference");
    assert_validation(client.messages().find("r", Some(0)).await, "limit");
    assert_validation(client.messages().find("r", Some(51)).await, "limit");
}

#[tokio::test]
async fn get_a_send() {
    let (server, client) = setup().await;
    let detail = |status: &str, completed: Value, failure: Value| {
        json!({ "data": {
            "id": SEND_ID, "reference": "order-1234", "code": "CMP-000002",
            "status": status, "recipients": 2,
            "credits": { "reserved": 2, "consumed": 2 },
            "counts": { "queued": 0, "submitted": 2, "delivered": 1, "failed": 0, "expired": 0 },
            "createdAt": "2026-10-12T14:44:00.986Z",
            "completedAt": completed, "failure": failure,
            "aFieldAddedLater": true
        }})
    };
    Mock::given(method("GET"))
        .and(path(format!("/v1/messages/{SEND_ID}")))
        .respond_with(ResponseTemplate::new(200).set_body_json(detail(
            "running",
            Value::Null,
            Value::Null,
        )))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/messages/CMP-000002"))
        .respond_with(ResponseTemplate::new(200).set_body_json(detail(
            "failed",
            json!("2026-10-12T14:45:00.000Z"),
            json!({ "code": "NOTHING_TO_SEND" }),
        )))
        .mount(&server)
        .await;

    let running = client.messages().get(SEND_ID).await.unwrap();
    assert_eq!(running.credits.consumed, 2);
    assert_eq!(running.counts.submitted, 2);
    assert_eq!(running.waiting(), 1);
    assert!(!running.status.is_final());
    assert_eq!(running.failure, None);

    let failed = client.messages().get("CMP-000002").await.unwrap();
    assert!(failed.status.is_final());
    assert_eq!(failed.failure.unwrap().code, FailureCode::NothingToSend);
}

#[tokio::test]
async fn an_id_cannot_change_the_endpoint() {
    let (server, client) = setup().await;
    Mock::given(any())
        .respond_with(ResponseTemplate::new(200))
        .expect(0)
        .mount(&server)
        .await;
    for id in ["", "../balance", "a/b", "a?x=1", "a#b", "%2e%2e"] {
        assert_validation(client.messages().get(id).await, "id");
        assert_validation(
            client
                .messages()
                .recipients(id, &RecipientQuery::new())
                .await,
            "id",
        );
        assert_validation(client.otp().get(id).await, "id");
    }
}

#[tokio::test]
async fn recipients_walk_every_page_with_the_same_filters() {
    let (server, client) = setup().await;
    let recipients_path = format!("/v1/messages/{SEND_ID}/recipients");
    Mock::given(method("GET"))
        .and(path(recipients_path.clone()))
        .and(query_param("limit", "1"))
        .and(query_param("status", "failed"))
        .and(query_param("to", "+66812345678"))
        .and(query_param_is_missing("cursor"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": [{
                "to": "+66812345678", "status": "delivered", "errorCode": null,
                "submittedAt": "2026-10-12T14:44:01.253Z",
                "deliveredAt": "2026-10-12T14:44:09.410Z"
            }],
            "nextCursor": "abc+/="
        })))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path(recipients_path))
        .and(query_param("limit", "1"))
        .and(query_param("status", "failed"))
        .and(query_param("cursor", "abc+/="))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": [{
                "to": "+66898765432", "status": "failed", "errorCode": "A_NEW_CODE",
                "submittedAt": null, "deliveredAt": null
            }],
            "nextCursor": null
        })))
        .expect(1)
        .mount(&server)
        .await;

    let query = RecipientQuery::new()
        .limit(1)
        .status(RecipientStatus::Failed)
        .to("+66812345678");
    let first = client.messages().recipients(SEND_ID, &query).await.unwrap();
    assert!(first.has_more());
    assert_eq!(first.data[0].status, RecipientStatus::Delivered);
    assert_eq!(first.data[0].error_code, None);

    let query = query.cursor(first.next_cursor.unwrap());
    let last = client.messages().recipients(SEND_ID, &query).await.unwrap();
    assert!(!last.has_more());
    // A code added later is kept, not a decoding error.
    assert_eq!(
        last.data[0].error_code.as_ref().unwrap().as_str(),
        "A_NEW_CODE"
    );

    for limit in [0, 1001] {
        assert_validation(
            client
                .messages()
                .recipients(SEND_ID, &RecipientQuery::new().limit(limit))
                .await,
            "limit",
        );
    }
}

// --- account ----------------------------------------------------------------

#[tokio::test]
async fn balance() {
    let (server, client) = setup().await;
    Mock::given(method("GET"))
        .and(path("/v1/balance"))
        .and(header("authorization", "Bearer sk_live_testkey"))
        .and(header_exists("user-agent"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": { "balance": 750998, "reserved": 2, "available": 750996 }
        })))
        .expect(1)
        .mount(&server)
        .await;

    let balance = client.balance().await.unwrap();
    assert_eq!(
        (balance.balance, balance.reserved, balance.available),
        (750_998, 2, 750_996)
    );
}

#[tokio::test]
async fn platform_status() {
    let (server, client) = setup().await;
    Mock::given(method("GET"))
        .and(path("/v1/status"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": {
                "status": "maintenance", "canSend": false, "canSendOtp": false,
                "canVerifyOtp": true,
                "message": "ปิดปรับปรุงระบบชั่วคราว คาดว่าเปิดได้ 15:00 น.",
                "since": "2026-12-16T06:30:00.000Z",
                "checkedAt": "2026-12-16T06:41:12.512Z"
            }
        })))
        .expect(1)
        .mount(&server)
        .await;

    let status = client.status().await.unwrap();
    assert_eq!(status.status, PlatformState::Maintenance);
    assert!(!status.can_send && !status.can_send_otp && status.can_verify_otp);
    assert!(status.message.unwrap().contains("15:00"));
}

#[tokio::test]
async fn blocked_words() {
    let (server, client) = setup().await;
    Mock::given(method("GET"))
        .and(path("/v1/blocked-words"))
        .and(header("authorization", "Bearer sk_live_testkey"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": { "words": ["คาสิโน", "แทงบอล", "บาคาร่า"], "total": 3 }
        })))
        .expect(1)
        .mount(&server)
        .await;

    let blocked = client.blocked_words().await.unwrap();
    assert_eq!(blocked.words, ["คาสิโน", "แทงบอล", "บาคาร่า"]);
    assert_eq!(blocked.total, 3);
}

// --- otp --------------------------------------------------------------------

#[tokio::test]
async fn otp_send_matches_the_documented_example() {
    let (server, client) = setup().await;
    let template = "รหัสยืนยัน {code} (อ้างอิง {ref}) ใช้ได้ 5 นาที";
    Mock::given(method("POST"))
        .and(path("/v1/otp/send"))
        .and(body_json(json!({
            "destination": "0812345678", "template": template, "codeLength": 6
        })))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({ "data": otp_json("SENT") })))
        .expect(1)
        .mount(&server)
        .await;

    let otp = client
        .otp()
        .send(&SendOtp::new("0812345678").template(template).code_length(6))
        .await
        .unwrap();
    assert_eq!(otp.id, OTP_ID);
    assert_eq!(otp.reference.as_deref(), Some("K7Q2PX"));
    assert_eq!(otp.status, OtpStatus::Sent);
    assert_eq!(otp.channel, OtpChannel::Api);
    assert_eq!(otp.verified_at, None);
}

#[test]
fn otp_limits() {
    let otp = || SendOtp::new("0812345678");
    otp().validate().unwrap();
    otp().code_length(4).ref_length(8).validate().unwrap();
    let longest = format!("{{code}}{}", "ก".repeat(294));
    otp().template(longest.clone()).validate().unwrap();

    assert_validation(SendOtp::new(" ").validate(), "destination");
    assert_validation(otp().template(longest + "ก").validate(), "template");
    assert_validation(otp().template("no code").validate(), "template");
    assert_validation(otp().code_length(3).validate(), "codeLength");
    assert_validation(otp().code_length(9).validate(), "codeLength");
    assert_validation(otp().ref_length(9).validate(), "refLength");
}

#[tokio::test]
async fn otp_verify() {
    let (server, client) = setup().await;
    for (pin, verified, reason, left) in [
        ("123456", true, Value::Null, 4),
        ("000000", false, json!("INVALID"), 3),
    ] {
        Mock::given(method("POST"))
            .and(path("/v1/otp/verify"))
            .and(body_json(json!({ "id": OTP_ID, "pin": pin })))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "data": {
                    "id": OTP_ID, "verified": verified,
                    "reason": reason, "attemptsLeft": left
                }
            })))
            .expect(1)
            .mount(&server)
            .await;
    }

    let right = client.otp().verify(OTP_ID, "123456").await.unwrap();
    assert!(right.verified);
    assert_eq!(right.reason, None);

    // A wrong code is an answer, not an error.
    let wrong = client.otp().verify(OTP_ID, "000000").await.unwrap();
    assert!(!wrong.verified);
    assert_eq!(wrong.reason, Some(VerifyReason::Invalid));
    assert_eq!(wrong.attempts_left, 3);

    for pin in ["", "12 34", "๑๒๓๔", "1234567890123"] {
        assert_validation(client.otp().verify(OTP_ID, pin).await, "pin");
    }
    assert_validation(client.otp().verify("", "123456").await, "id");
}

#[tokio::test]
async fn otp_list_and_get() {
    let (server, client) = setup().await;
    Mock::given(method("GET"))
        .and(path("/v1/otp"))
        .and(query_param("status", "VERIFIED"))
        .and(query_param("destination", "0812345678"))
        .and(query_param("limit", "20"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": [otp_json("VERIFIED")], "nextCursor": null
        })))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path(format!("/v1/otp/{OTP_ID}")))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({ "data": otp_json("EXPIRED") })),
        )
        .expect(1)
        .mount(&server)
        .await;

    let query = OtpQuery::new()
        .status(OtpStatus::Verified)
        .destination("0812345678")
        .limit(20);
    let page = client.otp().list(&query).await.unwrap();
    assert_eq!(page.data[0].status, OtpStatus::Verified);
    assert!(!page.has_more());

    let otp = client.otp().get(OTP_ID).await.unwrap();
    assert_eq!(otp.status, OtpStatus::Expired);

    assert_validation(
        client.otp().list(&OtpQuery::new().limit(101)).await,
        "limit",
    );
}

// --- errors -----------------------------------------------------------------

#[tokio::test]
async fn validation_error_lists_the_fields() {
    let (server, client) = setup().await;
    answer(
        &server,
        422,
        json!({ "error": {
            "code": "VALIDATION_FAILED",
            "message": "Some fields need attention.",
            "details": [{ "path": "to", "message": "Required" }]
        }}),
    )
    .await;

    let err = client.messages().send("k", &hello()).await.unwrap_err();
    assert_eq!(err.code(), Some(&ErrorCode::ValidationFailed));
    let api = err.as_api().unwrap();
    assert_eq!(api.status, 422);
    assert_eq!(api.field_errors()[0].path, "to");
    assert!(api.blocked_words().is_empty());
    assert!(!err.is_retryable());
    assert!(!err.is_outcome_unknown());
    assert_eq!(
        err.to_string(),
        "SMSMAX API error (HTTP 422, VALIDATION_FAILED): Some fields need attention. [to: Required]"
    );
}

#[tokio::test]
async fn error_details_by_code() {
    for (status, code, details) in [
        (422, ErrorCode::ContentBlocked, json!({ "words": ["bad"] })),
        (422, ErrorCode::DemoSenderLink, json!({ "links": ["x.co"] })),
        (409, ErrorCode::Conflict, json!({ "reason": "ALL_SKIPPED" })),
    ] {
        let (server, client) = setup().await;
        answer(
            &server,
            status,
            json!({ "error": { "code": code, "message": "m", "details": details } }),
        )
        .await;
        let err = client.messages().send("k", &hello()).await.unwrap_err();
        assert_eq!(err.code(), Some(&code));
        let api = err.as_api().unwrap();
        match code {
            ErrorCode::ContentBlocked => assert_eq!(api.blocked_words(), ["bad"]),
            ErrorCode::DemoSenderLink => assert_eq!(api.blocked_links(), ["x.co"]),
            _ => assert_eq!(api.conflict_reason(), Some("ALL_SKIPPED")),
        }
        assert!(api.field_errors().is_empty());
    }
}

#[tokio::test]
async fn rate_limited_reads_the_headers() {
    let (server, client) = setup().await;
    Mock::given(any())
        .respond_with(
            ResponseTemplate::new(429)
                .insert_header("retry-after", "17")
                .insert_header("x-ratelimit-limit", "60")
                .insert_header("x-ratelimit-remaining", "0")
                .insert_header("x-ratelimit-reset", "17")
                .set_body_json(json!({ "error": { "code": "RATE_LIMITED", "message": "m" } })),
        )
        .mount(&server)
        .await;

    let err = client.balance().await.unwrap_err();
    assert_eq!(err.code(), Some(&ErrorCode::RateLimited));
    assert_eq!(err.retry_after(), Some(Duration::from_secs(17)));
    let quota = err.as_api().unwrap().rate_limit.unwrap();
    assert_eq!((quota.limit, quota.remaining), (60, 0));
    assert!(err.is_retryable());
    assert!(!err.is_outcome_unknown());
}

#[tokio::test]
async fn what_a_server_error_says_about_the_outcome() {
    for (status, code, unknown) in [
        (500, "INTERNAL", true),
        (504, "OTP_OUTCOME_UNKNOWN", true),
        (502, "OTP_SEND_FAILED", false),
        (503, "MAINTENANCE", false),
    ] {
        let (server, client) = setup().await;
        let body = json!({ "error": { "code": code, "message": "m" } });
        answer(&server, status, body).await;
        let err = client
            .otp()
            .send(&SendOtp::new("0812345678"))
            .await
            .unwrap_err();
        assert!(err.is_retryable(), "{code}");
        assert_eq!(err.is_outcome_unknown(), unknown, "{code}");
    }
}

#[tokio::test]
async fn an_answer_that_is_not_the_api_error_format() {
    let (server, client) = setup().await;
    Mock::given(any())
        .respond_with(ResponseTemplate::new(502).set_body_string("ก".repeat(2000)))
        .mount(&server)
        .await;

    let err = client.messages().send("k", &hello()).await.unwrap_err();
    assert_eq!(err.code(), None);
    assert_eq!(err.as_api().unwrap().message.chars().count(), 501);
    assert!(err.is_retryable() && err.is_outcome_unknown());
}

#[tokio::test]
async fn an_unreadable_success_leaves_the_outcome_unknown() {
    let (server, client) = setup().await;
    answer(&server, 202, json!({ "data": {} })).await;
    let err = client.messages().send("k", &hello()).await.unwrap_err();
    assert!(matches!(err, Error::Decode { status: 202, .. }));
    assert!(err.is_outcome_unknown());
}

#[tokio::test]
async fn a_timeout_is_unknown_and_hides_the_url() {
    let server = MockServer::start().await;
    Mock::given(any())
        .respond_with(ResponseTemplate::new(200).set_delay(Duration::from_secs(5)))
        .mount(&server)
        .await;
    let client = Client::builder(KEY)
        .base_url(server.uri())
        .timeout(Duration::from_millis(100))
        .build()
        .unwrap();

    let query = OtpQuery::new().destination("0812345678");
    let err = client.otp().list(&query).await.unwrap_err();
    assert!(matches!(err, Error::Http(_)));
    assert!(err.is_retryable() && err.is_outcome_unknown());
    assert!(!format!("{err} {err:?}").contains("0812345678"));
}

#[tokio::test]
async fn a_refused_connection_sent_nothing() {
    // Bind a port and free it again, so nothing listens there.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    drop(listener);
    let client = Client::builder(KEY)
        .base_url(format!("http://{addr}"))
        .build()
        .unwrap();

    let err = client.messages().send("k", &hello()).await.unwrap_err();
    assert!(err.is_retryable());
    assert!(!err.is_outcome_unknown());
}

#[tokio::test]
async fn redirects_are_not_followed() {
    let (server, client) = setup().await;
    Mock::given(path("/v1/messages"))
        .respond_with(ResponseTemplate::new(301).insert_header("location", "/v1/elsewhere"))
        .mount(&server)
        .await;
    Mock::given(path("/v1/elsewhere"))
        .respond_with(ResponseTemplate::new(200))
        .expect(0)
        .mount(&server)
        .await;
    let err = client.messages().send("k", &hello()).await.unwrap_err();
    assert_eq!(err.as_api().unwrap().status, 301);
}

// --- client -----------------------------------------------------------------

#[test]
fn configuration() {
    assert_eq!(Client::new(KEY).unwrap().base_url(), "https://smsmax.io/v1");
    for key in ["", "  ", "sk_live\n1"] {
        assert!(matches!(Client::new(key), Err(Error::Config(_))));
    }
    assert!(matches!(
        Client::builder(KEY).base_url("smsmax.io").build(),
        Err(Error::Config(_))
    ));
}

#[test]
fn debug_hides_the_key() {
    let builder = Client::builder(KEY);
    let text = format!("{builder:?}");
    assert!(!text.contains(KEY));
    let client = builder.build().unwrap();
    assert!(!format!("{client:?} {:?}", client.messages()).contains(KEY));
}
