use super::*;
use std::collections::BTreeSet;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub method: String,
    pub path: String,
    pub body: Option<Value>,
}

pub trait Transport: Send + Sync {
    fn authorize<'a>(
        &'a self,
        policy: &'a Policy,
        write: bool,
    ) -> HostFuture<'a, Result<(), Error>>;
    fn request<'a>(&'a self, request: Request) -> HostFuture<'a, Result<Value, Error>>;
}

pub fn schema(policy: &Policy, response: &Value) -> Result<(), Error> {
    let data = &response["data"];
    if data["id"]["workspace_id"] != policy.workspace.as_str()
        || data["id"]["object_id"] != policy.list.as_str()
        || data["id"]["attribute_id"] != policy.attribute.as_str()
        || data["api_slug"] != "notes"
        || data["type"] != "text"
        || data["is_writable"] != true
        || data["is_multiselect"] != false
        || data["is_archived"] != false
    {
        return Err(Error::InvalidInput("the configured CRM field must be the current writable, single-value notes text attribute in the exact workspace/list".into()));
    }
    Ok(())
}

pub fn company(
    policy: &Policy,
    company: &Revision,
    response: &Value,
) -> Result<(Revision, String), Error> {
    let data = &response["data"];
    if data["id"]["workspace_id"] != policy.workspace.as_str()
        || data["id"]["record_id"] != company.as_str()
    {
        return Err(Error::AccessDenied);
    }
    let object = Revision::new(text(&data["id"]["object_id"])?)?;
    let name = text_values(&data["values"]["name"])?;
    if name.trim().is_empty() {
        return Err(Error::InvalidRecord);
    }
    Ok((object, name))
}

pub fn entry(
    policy: &Policy,
    company: &Revision,
    object: &Revision,
    name: &str,
    data: &Value,
    pages: u32,
) -> Result<Observation, Error> {
    if data["id"]["workspace_id"] != policy.workspace.as_str()
        || data["id"]["list_id"] != policy.list.as_str()
        || data["parent_record_id"] != company.as_str()
        || !(data["parent_object"] == "companies" || data["parent_object"] == object.as_str())
    {
        return Err(Error::AccessDenied);
    }
    let values = data["entry_values"]
        .as_object()
        .ok_or(Error::InvalidRecord)?;
    let notes = values
        .get("notes")
        .or_else(|| values.get(policy.attribute.as_str()));
    if let (Some(by_slug), Some(by_id)) =
        (values.get("notes"), values.get(policy.attribute.as_str()))
        && by_slug != by_id
    {
        return Err(Error::InvalidRecord);
    }
    let before = match notes {
        None => String::new(),
        Some(value) => text_values(value)?,
    };
    Ok(Observation {
        entry: Revision::new(text(&data["id"]["entry_id"])?)?,
        company: company.clone(),
        company_object: object.clone(),
        name: name.to_owned(),
        before,
        pages,
    })
}

pub async fn observe(service: &Service, company_id: &Revision) -> Result<Observation, Error> {
    let policy = &service.policy;
    let attr = service
        .request(
            Request {
                method: "GET".into(),
                path: format!(
                    "/v2/lists/{}/attributes/{}",
                    policy.list.as_str(),
                    policy.attribute.as_str()
                ),
                body: None,
            },
            false,
        )
        .await?;
    schema(policy, &attr)?;
    let record = service
        .request(
            Request {
                method: "GET".into(),
                path: format!("/v2/objects/companies/records/{}", company_id.as_str()),
                body: None,
            },
            false,
        )
        .await?;
    let (object, name) = company(policy, company_id, &record)?;
    let mut found = None;
    let mut seen = BTreeSet::new();
    for page in 0..policy.max_pages.get() {
        let offset = u64::from(page)
            .checked_mul(u64::from(policy.page_items.get()))
            .ok_or(Error::InvalidRecord)?;
        let response = service
            .request(
                Request {
                    method: "POST".into(),
                    path: format!("/v2/lists/{}/entries/query", policy.list.as_str()),
                    body: Some(json!({"limit":policy.page_items,"offset":offset})),
                },
                false,
            )
            .await?;
        let data = response["data"].as_array().ok_or(Error::InvalidRecord)?;
        if data.len() > policy.page_items.get() as usize {
            return Err(Error::InvalidRecord);
        }
        for row in data {
            if row["id"]["workspace_id"] != policy.workspace.as_str()
                || row["id"]["list_id"] != policy.list.as_str()
                || !seen.insert(text(&row["id"]["entry_id"])?.to_owned())
            {
                return Err(Error::InvalidRecord);
            }
            if row["parent_record_id"] == company_id.as_str() {
                if found.is_some() {
                    return Err(Error::InvalidInput("ambiguous company membership: more than one list entry; no create, merge or write is allowed".into()));
                }
                found = Some(entry(policy, company_id, &object, &name, row, page + 1)?);
            }
        }
        if data.len() < policy.page_items.get() as usize {
            let mut observation = found.ok_or_else(|| Error::InvalidInput("company has no entry in the completely read list; creation requires a separate workflow".into()))?;
            observation.pages = page + 1;
            return Ok(observation);
        }
    }
    Err(Error::InvalidInput(
        "CRM list coverage is incomplete: page budget exhausted; no proposal or write".into(),
    ))
}

pub fn write_request(run: &Run) -> Request {
    Request {
        method: "PATCH".into(),
        path: format!(
            "/v2/lists/{}/entries/{}",
            run.policy.list.as_str(),
            run.observation.entry.as_str()
        ),
        body: Some(
            json!({"data":{"entry_values":{(run.policy.attribute.as_str()):[{"value":run.after}]}}}),
        ),
    }
}

pub async fn readback(service: &Service, run: &Run) -> Result<Observation, Error> {
    let response = service
        .request(
            Request {
                method: "GET".into(),
                path: format!(
                    "/v2/lists/{}/entries/{}",
                    run.policy.list.as_str(),
                    run.observation.entry.as_str()
                ),
                body: None,
            },
            false,
        )
        .await?;
    let result = entry(
        &run.policy,
        &run.proposal.company,
        &run.observation.company_object,
        &run.observation.name,
        &response["data"],
        1,
    )?;
    if result.entry != run.observation.entry {
        return Err(Error::AccessDenied);
    }
    Ok(result)
}
fn text(value: &Value) -> Result<&str, Error> {
    value.as_str().ok_or(Error::InvalidRecord)
}

fn text_values(value: &Value) -> Result<String, Error> {
    let mut active = Vec::new();
    for value in value.as_array().ok_or(Error::InvalidRecord)? {
        if value["attribute_type"] != "text" {
            return Err(Error::InvalidRecord);
        }
        match value.get("active_until") {
            Some(Value::Null) => active.push(text(&value["value"])?),
            Some(Value::String(until)) if !until.is_empty() => (),
            _ => return Err(Error::InvalidRecord),
        }
    }
    match active.as_slice() {
        [] => Ok(String::new()),
        [value] => Ok((*value).to_owned()),
        _ => Err(Error::InvalidRecord),
    }
}
