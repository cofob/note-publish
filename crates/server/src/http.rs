//! `Http` over reqwest.

use note_publish_core::{Error, Http, Result};
use serde_json::Value;

pub struct Client(pub reqwest::Client);

async fn json(res: reqwest::Response) -> Result<Value> {
    let status = res.status();
    let text = res.text().await.map_err(Error::internal)?;
    if !status.is_success() {
        return Err(Error::internal(format!("upstream {status}: {text}")));
    }
    serde_json::from_str(&text).map_err(Error::internal)
}

#[async_trait::async_trait]
impl Http for Client {
    async fn get_json(&self, url: &str) -> Result<Value> {
        json(self.0.get(url).send().await.map_err(Error::internal)?).await
    }

    async fn post_form(&self, url: &str, form: &[(&str, &str)]) -> Result<Value> {
        json(
            self.0
                .post(url)
                .form(form)
                .send()
                .await
                .map_err(Error::internal)?,
        )
        .await
    }
}
