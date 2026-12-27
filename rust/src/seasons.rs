use serde::Serialize;

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SeasonMapping {
    pub release_index: usize,
    pub canonical_season_number: usize,
    pub canonical_season_episode_offset: u32,
    pub canonical_absolute_episode_offset: u32,
}

/// Only exact contiguous partitions are safe. The host chooses the release
/// chain, excludes specials and checks declared season numbers.
pub fn map_anime_releases_to_canonical_seasons(
    releases: &[u32],
    seasons: &[u32],
) -> Option<Vec<SeasonMapping>> {
    if releases.is_empty() || releases.contains(&0) || seasons.contains(&0) {
        return None;
    }
    let (mut season, mut offset, mut absolute) = (0, 0u32, 0u32);
    let mut result = Vec::with_capacity(releases.len());
    for (index, &count) in releases.iter().enumerate() {
        let length = *seasons.get(season)?;
        result.push(SeasonMapping {
            release_index: index,
            canonical_season_number: season + 1,
            canonical_season_episode_offset: offset,
            canonical_absolute_episode_offset: absolute,
        });
        offset = offset.checked_add(count)?;
        absolute = absolute.checked_add(count)?;
        match offset.cmp(&length) {
            std::cmp::Ordering::Greater => return None,
            std::cmp::Ordering::Equal => {
                season += 1;
                offset = 0;
            }
            _ => {}
        }
    }
    (offset == 0).then_some(result)
}
