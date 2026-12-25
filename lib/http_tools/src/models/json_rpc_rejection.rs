use actix_web::{
    http::{
        header::{ContentType, HeaderName, HeaderValue},
        StatusCode,
    },
    web::Bytes,
    HttpResponse,
};

/// A refusal of a `jsonRpc` route, already in the JSON-RPC format.
#[derive(Debug, Clone)]
pub struct JsonRpcRejection {
    status: StatusCode,
    headers: Vec<(HeaderName, HeaderValue)>,
    body: Option<Bytes>,
}

impl JsonRpcRejection {
    /// `body` is `None` when no call expects an answer.
    pub fn new(
        status: StatusCode,
        headers: Vec<(HeaderName, HeaderValue)>,
        body: Option<Bytes>,
    ) -> Self {
        Self {
            status,
            headers,
            body,
        }
    }

    pub fn status(&self) -> StatusCode {
        self.status
    }

    pub fn body(&self) -> Option<&Bytes> {
        self.body.as_ref()
    }

    pub fn response(&self) -> HttpResponse {
        let mut builder = HttpResponse::build(self.status);
        for (name, value) in &self.headers {
            builder.append_header((name.clone(), value.clone()));
        }
        let Some(body) = &self.body else {
            return builder.finish();
        };

        builder
            .insert_header(ContentType::json())
            .body(body.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_without_body_has_no_content_type() {
        let response =
            JsonRpcRejection::new(StatusCode::FORBIDDEN, vec![], None)
                .response();

        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        assert!(!response.headers().contains_key("content-type"));
    }
}
