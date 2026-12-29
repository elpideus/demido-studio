//! Model servers of the person's own over the API (`providers::own`): added, changed and looked at by the person only.
//! No tool of a model reaches these.

use super::*;
use crate::providers::own::{NewOwnServer, Own, OwnAddress, OwnModelChange, OwnServer, OwnServerChange};

/// Does it to its end, whatever becomes of the request: a tab closed half way must not leave a key without its server.
async fn to_the_end<T: Send + 'static>(work: impl Future<Output = Result<T>> + Send + 'static) -> Result<T> {
    tokio::spawn(work).await.map_err(|e| Error::Other(e.to_string()))?
}

fn own(app: &App) -> Arc<Own> {
    app.providers.own().clone()
}

/// The person's own model servers, with their models, as they were last seen. One not looked at for a minute is looked
/// at again behind this, and `provider.own.looked` says when something about it changed.
#[utoipa::path(get, path = "/api/v1/own-servers", tag = "providers", responses((status = 200, body = Vec<OwnServer>)))]
pub(super) async fn own_servers_list(State(app): State<App>) -> Result<Json<Vec<OwnServer>>> {
    let own = own(&app);
    let list = own.list()?;
    own.look_behind();
    Ok(Json(list))
}

/// Adds a model server: LM Studio, Ollama, llama.cpp's server, vLLM, or another that is asked the way OpenAI's API is. It
/// must answer with its list of models; those are offered in sessions from then on (of more than 40, the person picks).
/// 422 with the reason when it does not, wants a key, or would be sent one over the internet in the clear.
#[utoipa::path(post, path = "/api/v1/own-servers", tag = "providers", request_body = NewOwnServer, responses((status = 201, body = OwnServer), (status = 422, body = Problem), (status = 502, body = Problem)))]
pub(super) async fn own_server_add(State(app): State<App>, Json(new): Json<NewOwnServer>) -> Result<Response> {
    let own = own(&app);
    Ok((StatusCode::CREATED, Json(to_the_end(async move { own.add(new).await }).await?)).into_response())
}

#[derive(Deserialize, ToSchema)]
pub(super) struct AddressAsked {
    /// As the person has it: with or without `http://`, `/v1` or a `/` at its end.
    address: String,
}

/// Where an address leads: this computer, the home network or elsewhere, and whether what is sent there is encrypted.
/// Only its name is looked up; nothing is asked there. For saying so before a key is typed.
#[utoipa::path(post, path = "/api/v1/own-servers/where", tag = "providers", request_body = AddressAsked, responses((status = 200, body = OwnAddress), (status = 422, body = Problem), (status = 502, body = Problem)))]
pub(super) async fn own_server_where(State(app): State<App>, Json(asked): Json<AddressAsked>) -> Result<Json<OwnAddress>> {
    Ok(Json(own(&app).where_is(&asked.address).await?))
}

/// Changes a model server's name, address or key. With another address or key it must answer again.
#[utoipa::path(patch, path = "/api/v1/own-servers/{id}", tag = "providers", params(("id" = String, Path, description = "The server's id")), request_body = OwnServerChange, responses((status = 200, body = OwnServer), (status = 404, body = Problem), (status = 422, body = Problem), (status = 502, body = Problem)))]
pub(super) async fn own_server_change(State(app): State<App>, Path(id): Path<String>, Json(change): Json<OwnServerChange>) -> Result<Json<OwnServer>> {
    let own = own(&app);
    Ok(Json(to_the_end(async move { own.change(&id, change).await }).await?))
}

/// Lets a model server go, with its key. Nothing at the server changes. Sessions that used it keep what was said, and
/// need another model.
#[utoipa::path(delete, path = "/api/v1/own-servers/{id}", tag = "providers", params(("id" = String, Path, description = "The server's id")), responses((status = 200, body = OwnServer), (status = 404, body = Problem)))]
pub(super) async fn own_server_remove(State(app): State<App>, Path(id): Path<String>) -> Result<Json<OwnServer>> {
    let own = own(&app);
    Ok(Json(to_the_end(async move { own.remove(&id).await }).await?))
}

/// Asks a model server for its models again. When it does not answer, `state` and `problem` say so.
#[utoipa::path(post, path = "/api/v1/own-servers/{id}/look", tag = "providers", params(("id" = String, Path, description = "The server's id")), responses((status = 200, body = OwnServer), (status = 404, body = Problem)))]
pub(super) async fn own_server_look(State(app): State<App>, Path(id): Path<String>) -> Result<Json<OwnServer>> {
    Ok(Json(own(&app).look(&id).await?))
}

/// Offers one of a server's models in sessions or not, and takes down what the person says of it where the server says
/// nothing: how much it holds, whether it takes pictures, whether it thinks.
#[utoipa::path(put, path = "/api/v1/own-servers/{id}/models", tag = "providers", params(("id" = String, Path, description = "The server's id")), request_body = OwnModelChange, responses((status = 200, body = OwnServer), (status = 404, body = Problem), (status = 422, body = Problem)))]
pub(super) async fn own_server_model(State(app): State<App>, Path(id): Path<String>, Json(change): Json<OwnModelChange>) -> Result<Json<OwnServer>> {
    Ok(Json(own(&app).change_model(&id, change)?))
}
