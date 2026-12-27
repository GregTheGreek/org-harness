use super::*;

pub(super) async fn verify(sql: Arc<dyn Sql + Send + Sync>) -> Result<()> {
    let mut policy = Policy::local()?;
    let owner = PrincipalId::new("owner")?;
    policy.scope = Scope::new(
        OrganizationId::new("transfer")?,
        owner.clone(),
        ProjectId::new("private")?,
    );
    let mut team = Team::open_hosted(sql.clone(), policy.clone(), "fixture".into()).await?;
    let procedure = json!({"id":"brief","revision":"v3","title":"Prepare","description":"Check the current reporting period","required":["lookup"],"instructions":"Compare changes and cite the source."});
    let mut existing = procedure.clone();
    existing["id"] = json!("Brief-2");
    let catalog = json!({
        "execution":{"provider":"codex","model":"fixture-model"},
        "accounts":[{"id":"source","service":"work","label":"private-label","self_identity":"private-member","configuration":"config-v1","health":{"status":"available"}}],
        "capabilities":[{"id":"lookup","account":"source","tool":{"name":"lookup_record","description":"private-description","parameters":{"type":"object"}}}],
        "procedures":[existing,procedure],"selected":["brief"],"writing":null
    });
    call(
        &mut team,
        &owner,
        json!({"op":"catalog_replace","expected":null,"catalog":catalog}),
    )
    .await?;
    let pin = call(&mut team, &owner, json!({"op":"host_health"})).await?["catalog"]["pin"].clone();
    let request = |command: Value| json!({"op":"procedure_transfer","pin":pin,"command":command});
    let export = request(json!({"op":"export","id":"brief","expected":"v3"}));
    let copy = call(&mut team, &owner, export.clone()).await?;
    assert_eq!(copy, json!({"procedure":procedure}));
    assert!(!copy.to_string().contains("private-"));
    let preview = |p: Value| request(json!({"op":"preview","procedure":p}));
    for (key, value) in [
        ("id", json!("COMPACT")),
        ("id", json!("org-secret")),
        ("required", json!(["missing"])),
        ("accounts", json!([])),
    ] {
        let mut invalid = procedure.clone();
        invalid[key] = value;
        assert!(call(&mut team, &owner, preview(invalid)).await.is_err());
    }
    let reviewed = call(&mut team, &owner, preview(procedure.clone())).await?;
    assert_eq!(reviewed["procedure"]["id"], "brief-3");
    assert_eq!(
        reviewed["targets"],
        json!([{"capability":"lookup","account":"source","tool":"lookup_record"}])
    );
    let mut accept =
        request(json!({"op":"approve","procedure":procedure,"proof":reviewed["proof"]}));
    accept["command"]["procedure"]["instructions"] = json!("Changed");
    assert!(call(&mut team, &owner, accept.clone()).await.is_err());
    assert_eq!(
        call(&mut team, &owner, json!({"op":"catalog_read"})).await?["catalog"],
        catalog
    );
    accept["command"]["procedure"] = procedure;
    let installed = call(&mut team, &owner, accept.clone()).await?;
    assert_eq!(installed["status"], "installed");
    let mut team = Team::open_hosted(sql, policy, "restart".into()).await?;
    assert!(call(&mut team, &owner, export).await.is_err());
    assert!(call(&mut team, &owner, accept).await.is_err());
    let saved = call(&mut team, &owner, json!({"op":"catalog_read"})).await?;
    let mut expected = catalog;
    expected["procedures"]
        .as_array_mut()
        .unwrap()
        .push(reviewed["procedure"].clone());
    assert_eq!(saved["catalog"], expected);
    assert_eq!(
        call(&mut team, &owner, json!({"op":"host_health"})).await?["catalog"]["pin"],
        installed["pin"]
    );
    Ok(())
}
