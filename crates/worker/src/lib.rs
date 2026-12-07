//! Cloudflare Worker: D1 for SQL, R2 for blobs, static assets served by Workers Assets.

use std::sync::Arc;

use bytes::Bytes;
use note_publish_core::{AppState, Blob, BlobStore, Config, Http, Param, Sql, gc, log, router};
use serde_json::Value;
use tower_service::Service;
use wasm_bindgen::JsValue;
use worker::send::{SendFuture, SendWrapper};
use worker::{
    Bucket, Context, D1Database, Env, Fetch, Headers, HttpRequest, Method, Range, Request,
    RequestInit, ScheduleContext, ScheduledEvent, event,
};

type CoreResult<T> = note_publish_core::Result<T>;

fn err(e: impl std::fmt::Display) -> note_publish_core::Error {
    note_publish_core::Error::internal(e)
}

struct D1(SendWrapper<D1Database>);

fn js_params(params: Vec<Param>) -> Vec<JsValue> {
    params
        .into_iter()
        .map(|p| match p {
            Param::Null => JsValue::NULL,
            // D1 binds JS numbers; ids and timestamps fit into 2^53.
            #[allow(clippy::cast_precision_loss)]
            Param::Int(v) => JsValue::from_f64(v as f64),
            Param::Text(v) => JsValue::from_str(&v),
        })
        .collect()
}

#[async_trait::async_trait]
impl Sql for D1 {
    async fn query(&self, sql: &str, params: Vec<Param>) -> CoreResult<Vec<Value>> {
        SendFuture::new(async {
            let stmt = self.0.prepare(sql).bind(&js_params(params)).map_err(err)?;
            stmt.all()
                .await
                .map_err(err)?
                .results::<Value>()
                .map_err(err)
        })
        .await
    }

    async fn execute(&self, sql: &str, params: Vec<Param>) -> CoreResult<u64> {
        SendFuture::new(async {
            let stmt = self.0.prepare(sql).bind(&js_params(params)).map_err(err)?;
            let meta = stmt.run().await.map_err(err)?.meta().map_err(err)?;
            Ok(meta.and_then(|m| m.changes).unwrap_or(0) as u64)
        })
        .await
    }
}

struct R2(SendWrapper<Bucket>);

#[async_trait::async_trait]
impl BlobStore for R2 {
    async fn put(&self, key: &str, bytes: Bytes) -> CoreResult<()> {
        SendFuture::new(async {
            self.0
                .put(key, bytes.to_vec())
                .execute()
                .await
                .map_err(err)?;
            Ok(())
        })
        .await
    }

    async fn get(&self, key: &str, range: Option<(u64, Option<u64>)>) -> CoreResult<Option<Blob>> {
        SendFuture::new(async {
            let mut req = self.0.get(key);
            if let Some((offset, len)) = range {
                req = req.range(match len {
                    Some(length) => Range::OffsetWithLength { offset, length },
                    None => Range::OffsetToEnd { offset },
                });
            }
            let Some(obj) = req.execute().await.map_err(err)? else {
                return Ok(None);
            };
            let size = obj.size();
            let body = obj.body().ok_or_else(|| err("R2 object without body"))?;
            let bytes = Bytes::from(body.bytes().await.map_err(err)?);
            Ok(Some(Blob {
                bytes,
                size,
                offset: range.map_or(0, |(o, _)| o),
            }))
        })
        .await
    }

    async fn delete(&self, key: &str) -> CoreResult<()> {
        SendFuture::new(async { self.0.delete(key).await.map_err(err) }).await
    }
}

struct FetchHttp;

async fn fetch_json(req: Request) -> CoreResult<Value> {
    let mut res = Fetch::Request(req).send().await.map_err(err)?;
    let text = res.text().await.map_err(err)?;
    if !(200..300).contains(&res.status_code()) {
        return Err(err(format!("upstream {}: {text}", res.status_code())));
    }
    serde_json::from_str(&text).map_err(err)
}

#[async_trait::async_trait]
impl Http for FetchHttp {
    async fn get_json(&self, url: &str) -> CoreResult<Value> {
        SendFuture::new(async { fetch_json(Request::new(url, Method::Get).map_err(err)?).await })
            .await
    }

    async fn post_form(&self, url: &str, form: &[(&str, &str)]) -> CoreResult<Value> {
        SendFuture::new(async {
            let body = form
                .iter()
                .map(|(k, v)| format!("{}={}", urlencode(k), urlencode(v)))
                .collect::<Vec<_>>()
                .join("&");
            let headers = Headers::new();
            headers
                .set("content-type", "application/x-www-form-urlencoded")
                .map_err(err)?;
            let mut init = RequestInit::new();
            init.with_method(Method::Post)
                .with_headers(headers)
                .with_body(Some(JsValue::from_str(&body)));
            fetch_json(Request::new_with_init(url, &init).map_err(err)?).await
        })
        .await
    }
}

#[wasm_bindgen::prelude::wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_name = encodeURIComponent)]
    fn urlencode(s: &str) -> String;
}

fn state(env: &Env) -> worker::Result<AppState> {
    let get = |k: &str| {
        env.var(k)
            .map(|v| v.to_string())
            .or_else(|_| env.secret(k).map(|v| v.to_string()))
            .ok()
            .filter(|v| !v.is_empty())
    };
    let config = Config::from_env(get).map_err(worker::Error::RustError)?;
    Ok(AppState {
        db: Arc::new(D1(SendWrapper::new(env.d1("DB")?))),
        blobs: Arc::new(R2(SendWrapper::new(env.bucket("BLOBS")?))),
        http: Arc::new(FetchHttp),
        config: Arc::new(config),
    })
}

#[event(fetch)]
async fn fetch(
    req: HttpRequest,
    env: Env,
    _ctx: Context,
) -> worker::Result<axum::http::Response<axum::body::Body>> {
    match state(&env) {
        Ok(state) => Ok(router(state).call(req).await?),
        Err(e) => {
            log(&format!("setup failed: {e}"));
            let page = note_publish_core::page::error_page(
                "cofob share",
                axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                "",
            );
            Ok(page)
        }
    }
}

#[event(scheduled)]
async fn scheduled(_event: ScheduledEvent, env: Env, _ctx: ScheduleContext) {
    match state(&env) {
        Ok(state) => match gc(&state).await {
            Ok(n) => log(&format!("gc: removed {n} blobs")),
            Err(e) => log(&format!("gc failed: {}", e.message)),
        },
        Err(e) => log(&format!("gc: bad config: {e}")),
    }
}
