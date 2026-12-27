use super::*;
fn russian(lang: Option<&str>) -> bool {
    matches!(lang, None | Some("ru" | "ru-RU"))
}
impl SearchQuery {
    pub(crate) fn validate(&mut self) -> Result<(), Error> {
        for s in [&mut self.title, &mut self.genre] {
            *s = s
                .take()
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty())
        }
        if !russian(self.language.as_deref())
            || self.limit.is_some_and(|n| n > 100)
            || self.offset > 250
            || self.offset + self.limit.unwrap_or(0) > 250
            || self.offset > 0 && self.limit.is_none()
            || self.title.as_ref().is_some_and(|s| s.chars().count() > 300)
            || self.genre.as_ref().is_some_and(|s| s.chars().count() > 100)
            || self
                .minimum_rating
                .is_some_and(|v| !(0.0..=10.).contains(&v))
            || self.title.is_none()
                && self.genre.is_none()
                && self.year.is_none()
                && self.minimum_rating.is_none()
        {
            return Err(Error::InvalidQuery);
        }
        Ok(())
    }
    fn target(&self, p: MetadataProvider) -> usize {
        let Some(limit) = self.limit else {
            return if matches!(p, Ani | Cinemeta | Maze) || p == Official && self.title.is_some() {
                10
            } else {
                20
            };
        };
        let n = self.offset + limit;
        match &self.title {
            None => n,
            Some(t) if self.r#type.is_none() && t.chars().count() <= 4 && !t.contains(' ') => {
                (n * 10).clamp(50, 250)
            }
            _ => (n * 5).clamp(12, 250),
        }
    }
    pub(super) fn matches(&self, c: &Candidate, f: &Fields) -> bool {
        self.year.is_none_or(|y| c.year == Some(y))
            && self
                .genre
                .as_ref()
                .is_none_or(|g| f.genres.iter().any(|n| genre_key(n) == genre_key(g)))
            && self
                .minimum_rating
                .is_none_or(|min| f.ratings.iter().any(|r| r.value / r.max * 10. >= min))
    }
    fn broader(&self) -> Option<Self> {
        let title = self.title.as_ref()?;
        let parts: Vec<_> = title.split_whitespace().collect();
        let n = title.chars().count();
        let value = if parts.len() >= 3 && parts.last()?.chars().count() >= 4 {
            parts[..parts.len() - 1].join(" ")
        } else if (6..=8).contains(&n) && title.chars().all(|c| matches!(c, 'А'..='я' | 'ё' | 'Ё'))
        {
            let mut value = title.clone();
            value.insert(title.char_indices().nth(n / 2)?.0, ' ');
            value
        } else {
            return None;
        };
        Some(Self {
            title: Some(value),
            ..self.clone()
        })
    }
}
fn conflict(a: &ExternalIds, b: &ExternalIds) -> bool {
    a.iter()
        .any(|(k, v)| b.get(k).is_some_and(|other| v != other))
}
fn compatible(a: &ExternalIds, b: &ExternalIds) -> bool {
    !conflict(a, b) && a.keys().any(|k| b.contains_key(k))
}
fn complete(c: &Candidate, f: &Fields) -> bool {
    c.year.is_some()
        && f.description.is_some()
        && f.poster.is_some()
        && f.backdrop.is_some()
        && (c.r#type != Anime
            || c.ids.contains_key(&Shikimori)
                && c.ids.contains_key(&MyAnimeList)
                && f.anime_kind.as_deref().is_some_and(|s| s != "unknown"))
}
impl<F, R> MetadataClient<F>
where
    F: FnMut(IdentityRequest) -> R,
    R: Future<Output = Result<Vec<u8>, Error>>,
{
    pub(crate) async fn resolve(
        &mut self,
        kind: MediaType,
        ids: &ExternalIds,
    ) -> Result<Resolution, Error> {
        crate::identity::resolve(
            kind,
            &json!(ids),
            &self.identity_sources,
            &mut self.fetch,
            self.engine.as_ref(),
        )
        .await
    }
    async fn lookup(
        &mut self,
        p: MetadataProvider,
        kind: Option<MediaType>,
        ids: &ExternalIds,
    ) -> Result<Option<Row>, Error> {
        if p.types() == [Anime] {
            return self.anime_details(p, ids).await;
        }
        let mut result = None;
        for &t in p.types() {
            if kind.is_some_and(|k| k != t) {
                continue;
            }
            if let Some(row) = self.catalog_details(p, t, ids).await? {
                if result.is_some() {
                    return Ok(None);
                }
                result = Some(row);
            }
        }
        Ok(result)
    }
    pub(crate) async fn prepare_details(
        &mut self,
        mut q: DetailsQuery,
    ) -> Result<(DetailsQuery, Vec<Resolution>), Error> {
        if !russian(q.language.as_deref()) || !valid_ids(&q.ids) {
            return Err(Error::InvalidQuery);
        }
        let mut identities = vec![];
        if !q.primary(&self.providers) && !self.identity_sources.is_empty() {
            if let Some(kind) = q.r#type {
                let resolution = self.resolve(kind, &q.ids).await?;
                q.ids = resolution.ids.clone();
                identities.push(resolution)
            } else {
                let kinds: &[_] = if [Shikimori, AniList, MyAnimeList]
                    .iter()
                    .any(|k| q.ids.contains_key(k))
                {
                    &[Anime]
                } else {
                    &[Movie, Series, Anime]
                };
                for &kind in kinds {
                    identities.push(self.resolve(kind, &q.ids).await?)
                }
                if let Some(found) = unique_identity(&identities) {
                    q.r#type = Some(found.r#type);
                    q.ids = found.ids.clone()
                }
            }
        }
        Ok((q, identities))
    }
    pub async fn details(
        &mut self,
        q: DetailsQuery,
    ) -> Result<MetadataResponse<Option<Metadata>>, Error> {
        let (q, mut identities) = self.prepare_details(q).await?;
        let mut response = self.resolved_details(q).await?;
        identities.append(&mut response.identities);
        response.identities = identities;
        Ok(response)
    }
    pub(crate) async fn resolved_details(
        &mut self,
        q: DetailsQuery,
    ) -> Result<MetadataResponse<Option<Metadata>>, Error> {
        let mut out = MetadataResponse::new(None);
        let routed = q.primary(&self.providers);
        let mut rows = vec![];
        let mut selected_primary = false;
        let mut budget = runtime::Budget::new(self.engine.as_ref());
        let start = tokio::time::Instant::now();
        let mut fallback = None;
        for p in self.providers.clone() {
            if !p.supports(q.r#type, &q.ids) {
                continue;
            }
            let cap = if routed && self.engine.is_some() {
                use std::time::Duration;
                if p.primary() {
                    Some(start + Duration::from_secs(2))
                } else {
                    let now = tokio::time::Instant::now();
                    let end = *fallback.get_or_insert(
                        (now + Duration::from_millis(3500)).min(start + Duration::from_secs(6)),
                    );
                    if now >= end {
                        break;
                    }
                    Some(end)
                }
            } else {
                None
            };
            let mut result = budget
                .run(p.name(), cap, self.lookup(p, q.r#type, &q.ids))
                .await;
            if p.primary()
                && cap.is_some_and(|d| tokio::time::Instant::now() < d)
                && matches!(&result,Err(Error::Providers(e)) if e.iter().any(|f|f.retryable))
            {
                out.record(p, result)?;
                result = budget
                    .run(p.name(), cap, self.lookup(p, q.r#type, &q.ids))
                    .await;
            }
            let Some(result) = out.record(p, result)? else {
                continue;
            };
            out.counts.insert(p.name(), usize::from(result.is_some()));
            let Some(row) = result else { continue };
            let c = &row.candidate;
            let valid = compatible(&q.ids, &c.ids);
            if !valid || p.primary() && !complete(c, &row.fields) {
                out.providers.failed.push(Failure {
                    provider: p.name().into(),
                    code: FailureCode::ProviderInvalidResponse,
                    retryable: false,
                    message: "Incompatible or incomplete metadata".into(),
                });
                continue;
            }
            if routed && p != Ani && complete(c, &row.fields) {
                selected_primary = p.primary();
                rows = vec![row];
                break;
            }
            rows.push(row);
        }
        let composite = rows.len() > 1
            && rows.iter().any(|r| {
                r.candidate.provider != Ani.name()
                    && r.candidate.year.is_some()
                    && r.fields.description.is_some()
            })
            && rows.iter().enumerate().all(|(i, r)| {
                rows[..i].iter().all(|other| {
                    other.candidate.r#type == r.candidate.r#type
                        && !conflict(&other.candidate.ids, &r.candidate.ids)
                })
            });
        let entries: Vec<_> = rows.iter().map(|r| r.candidate.clone()).collect();
        let query = MergeQuery {
            ids: q.ids,
            r#type: q.r#type,
            language: Some("ru".into()),
            title: None,
        };
        let mut notes = vec![];
        if let Some(group) = merge_details(&entries, &query, &mut notes) {
            let mut m = assemble(group, &rows, &entries);
            if !routed
                || complete(&m.item, &m.fields)
                    && (composite || rows.len() == 1 && m.item.provider != Ani.name())
            {
                if !selected_primary && !self.identity_sources.is_empty() {
                    let resolved = self.resolve(m.item.r#type, &m.item.ids).await?;
                    m.item.ids = resolved.ids.clone();
                    out.identities.push(resolved)
                }
                if routed && !selected_primary {
                    out.warnings.push(json!({"code":"METADATA_FALLBACK_USED"}));
                }
                out.data = Some(m)
            }
        }
        out.warnings.extend(notes.iter().map(|w| json!(w)));
        out.finish()
    }
    async fn discover(&mut self, p: MetadataProvider, q: &SearchQuery) -> Result<Vec<Row>, Error> {
        let target = q.target(p);
        if p.types() == [Anime] {
            return self.anime_search(p, q, target).await;
        }
        let mut rows = vec![];
        for &kind in p.types() {
            if q.r#type.is_some_and(|k| k != kind) {
                continue;
            }
            rows.extend(self.catalog_search(p, kind, q, target).await?);
            if p == Wiki {
                break;
            }
        }
        Ok(rows)
    }
    async fn collect(
        &mut self,
        budget: &mut runtime::Budget,
        providers: &[MetadataProvider],
        q: &SearchQuery,
        rows: &mut Vec<Row>,
        out: &mut MetadataResponse<Vec<Metadata>>,
    ) -> Result<(), Error> {
        let first = out.providers.requested.is_empty();
        let mut attempts = if let Some(engine) = &self.engine {
            let limits = engine.limits();
            futures_util::future::try_join_all(providers.iter().map(|&p| {
                let until = budget.until(p.name(), None);
                let limits = &limits;
                async move {
                    let result = limits
                        .call(p.name(), until, engine.client().discover(p, q))
                        .await;
                    runtime::outcome(result).map(|v| (p, v))
                }
            }))
            .await?
        } else {
            let mut attempts = vec![];
            for &p in providers {
                let result = self.discover(p, q).await;
                if result.as_ref().is_err_and(|e| *e == Error::Cancelled) {
                    return Err(Error::Cancelled);
                }
                attempts.push((p, result));
            }
            attempts
        };
        if first
            && self.engine.is_some()
            && attempts
                .iter()
                .all(|(_, r)| matches!(r, Err(Error::Providers(_))))
        {
            for (p, result) in &mut attempts {
                if matches!(result,Err(Error::Providers(e)) if e.iter().any(|f|f.retryable))
                    && tokio::time::Instant::now() < budget.until(p.name(), None)
                {
                    *result = budget.run(p.name(), None, self.discover(*p, q)).await;
                }
            }
        }
        for (p, result) in attempts {
            if let Some(found) = out.record(p, result)? {
                out.counts.insert(p.name(), found.len());
                for r in found {
                    if !rows
                        .iter()
                        .any(|other| other.candidate.id == r.candidate.id)
                    {
                        rows.push(r)
                    }
                }
            }
        }
        Ok(())
    }
    async fn enrich(
        &mut self,
        budget: &mut runtime::Budget,
        item: &mut Metadata,
        routed: bool,
        fallback: bool,
        failed: &[Failure],
    ) -> Result<(), Error> {
        let f = &mut item.fields;
        if item.item.ids.is_empty()
            || f.poster.is_some() && f.description.is_some() && !f.ratings.is_empty()
        {
            return Ok(());
        }
        for p in self.providers.clone() {
            if routed && p.primary() == fallback
                || !p.supports(Some(item.item.r#type), &item.item.ids)
                || item.sources.iter().any(|s| s.provider == p.name())
                || failed.iter().any(|e| e.provider == p.name())
            {
                continue;
            }
            if let Some(row) = optional(
                budget
                    .run(
                        p.name(),
                        None,
                        self.lookup(p, Some(item.item.r#type), &item.item.ids),
                    )
                    .await,
            )? && compatible(&item.item.ids, &row.candidate.ids)
            {
                item.sources.push(row.source());
                for (k, v) in row.candidate.ids {
                    if let std::collections::btree_map::Entry::Vacant(slot) = item.item.ids.entry(k)
                    {
                        item.origins["ids"][scalar(&json!(k))] = json!(p.name());
                        slot.insert(v);
                    }
                }
                for (key, field, value) in [
                    ("poster", &mut f.poster, row.fields.poster),
                    ("backdrop", &mut f.backdrop, row.fields.backdrop),
                    ("description", &mut f.description, row.fields.description),
                ] {
                    if field.is_none() && value.is_some() {
                        *field = value;
                        item.origins[key] = json!(p.name())
                    }
                }
                if f.ratings.is_empty() {
                    f.ratings = row.fields.ratings
                }
                if f.genres.is_empty() {
                    f.genres = row.fields.genres.iter().map(|g| local_genre(g)).collect()
                }
            }
            break;
        }
        Ok(())
    }
    pub async fn search(
        &mut self,
        mut q: SearchQuery,
    ) -> Result<MetadataResponse<Vec<Metadata>>, Error> {
        q.validate()?;
        let mut out = MetadataResponse::new(vec![]);
        if q.limit == Some(0) {
            return Ok(out);
        }
        let eligible: Vec<_> = self
            .providers
            .iter()
            .copied()
            .filter(|p| {
                p.supports(q.r#type, &ExternalIds::new())
                    && (q.title.is_some() || !matches!(p, Maze | Wiki))
            })
            .collect();
        let routed = eligible.iter().any(|p| p.primary());
        let (primary, fallback): (Vec<_>, Vec<_>) = eligible
            .into_iter()
            .filter(|p| !routed || *p != Ani)
            .partition(|p| {
                if routed {
                    p.primary()
                } else {
                    !matches!(p, Maze | Wiki)
                }
            });
        let mut rows = vec![];
        let mut budget = runtime::Budget::new(self.engine.as_ref());
        self.collect(&mut budget, &primary, &q, &mut rows, &mut out)
            .await?;
        let broader = q.broader();
        let mut ranked = rank(&rows, &q, &mut vec![]);
        if let Some(b) = &broader
            && !ranked.iter().any(|r| {
                std::iter::once(&r.item.title)
                    .chain(&r.item.original_title)
                    .any(|t| {
                        normalize_title(t) == normalize_title(q.title.as_deref().unwrap_or(""))
                    })
            })
        {
            self.collect(&mut budget, &primary, b, &mut rows, &mut out)
                .await?;
            ranked = rank(&rows, &q, &mut vec![])
        }
        let used = ranked.is_empty() && !fallback.is_empty();
        if used {
            self.collect(
                &mut budget,
                &fallback,
                broader.as_ref().unwrap_or(&q),
                &mut rows,
                &mut out,
            )
            .await?
        }
        if (used || !routed) && !self.identity_sources.is_empty() {
            for item in rank(&rows, &q, &mut vec![]).into_iter().take(12) {
                if item.item.ids.is_empty() {
                    continue;
                }
                let resolved = self.resolve(item.item.r#type, &item.item.ids).await?;
                for r in &mut rows {
                    if item
                        .sources
                        .iter()
                        .any(|s| s.provider == r.candidate.provider && s.ids == r.candidate.ids)
                        && !conflict(&resolved.ids, &r.candidate.ids)
                    {
                        r.source_ids = Some(r.candidate.ids.clone());
                        r.candidate.ids.extend(resolved.ids.clone());
                    }
                }
                out.identities.push(resolved)
            }
        }
        let mut ranked = rank(&rows, &q, &mut out.warnings);
        for item in ranked.iter_mut().take(q.limit.unwrap_or(6).min(6)) {
            self.enrich(&mut budget, item, routed, used, &out.providers.failed)
                .await?
        }
        out.data = ranked
            .into_iter()
            .filter(|r| q.matches(&r.item, &r.fields))
            .skip(q.offset)
            .take(q.limit.unwrap_or(usize::MAX))
            .collect();
        out.finish()
    }
}
