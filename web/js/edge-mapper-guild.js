/**
 * Guild panel of the Edge Mapper tab: the explorer profile (XP, level, badges, day streak,
 * kilometres of routes) and the two languages names are tagged in.
 */

import { fetchEdgeSettings, fetchExplorerProfile, saveEdgeSettings } from "./edge-mapper-api.js";
import { escapeHtml } from "./edge-mapper-format.js";
import { EDGE_DATA_CHANGED_EVENT, EDGE_PANEL_OPENED_EVENT, showEdgeToast } from "./edge-mapper-shared.js";

const element = (id) => document.getElementById(id);

async function renderProfile() {
  const container = element("edge-profile");
  try {
    const profile = await fetchExplorerProfile();
    const progressPercent = profile.xp_for_next_level ? Math.round((profile.xp_into_level / profile.xp_for_next_level) * 100) : 0;
    const badges = profile.badges
      .map(
        (badge) =>
          '<li class="flex items-start gap-2 ' + (badge.unlocked ? "text-ink-primary" : "text-ink-muted opacity-70") + '">' +
          '<span class="material-symbols-outlined text-[16px] ' + (badge.unlocked ? "text-amber-pin" : "") + '" aria-hidden="true">' +
          (badge.unlocked ? "workspace_premium" : "lock") + "</span>" +
          '<span class="font-body text-body-sm"><span class="font-label text-label-sm">' + escapeHtml(badge.title) + "</span> · " +
          escapeHtml(badge.description) + "</span></li>",
      )
      .join("");
    container.innerHTML =
      '<div class="flex items-baseline justify-between gap-2">' +
      '<span class="font-headline text-headline-md">Level ' + profile.level + " · " + escapeHtml(profile.rank_title) + "</span>" +
      '<span class="font-mono text-mono-sm ios-metric text-accent-cyan">' + profile.xp + " XP</span></div>" +
      '<div class="h-1.5 rounded-full bg-white/15 overflow-hidden" role="progressbar" aria-valuemin="0" aria-valuemax="100" aria-valuenow="' +
      progressPercent + '"><div class="h-full bg-accent-cyan" style="width:' + progressPercent + '%"></div></div>' +
      '<p class="font-mono text-mono-sm ios-metric text-ink-muted">' + profile.xp_into_level + " / " + profile.xp_for_next_level +
      " XP to the next level · " + profile.active_day_streak + " day streak · " + profile.total_trail_kilometers.toFixed(1) +
      " km of routes · " + profile.unlocked_badge_count + "/" + profile.badges.length + " badges</p>" +
      '<p class="font-body text-body-sm text-ink-secondary">' + escapeHtml(profile.daily_tip) + "</p>" +
      '<ul class="flex flex-col gap-1">' + badges + "</ul>";
  } catch (error) {
    container.innerHTML = '<p class="font-body text-body-sm text-coral-north">' + escapeHtml(error.message) + "</p>";
  }
}

async function loadLanguages() {
  try {
    const languages = await fetchEdgeSettings();
    element("edge-language-primary").value = languages.primary_language;
    element("edge-language-secondary").value = languages.secondary_language;
  } catch (error) {
    showEdgeToast(error.message, 6000);
  }
}

async function saveLanguages() {
  try {
    const saved = await saveEdgeSettings({
      primary_language: element("edge-language-primary").value,
      secondary_language: element("edge-language-secondary").value,
    });
    element("edge-language-primary").value = saved.primary_language;
    element("edge-language-secondary").value = saved.secondary_language;
    showEdgeToast("Names will be tagged in " + saved.primary_language + " and " + saved.secondary_language);
  } catch (error) {
    showEdgeToast(error.message, 6000);
  }
}

export function initGuildPanel() {
  element("edge-languages-save").addEventListener("click", saveLanguages);
  window.addEventListener(EDGE_PANEL_OPENED_EVENT, (event) => {
    if (event.detail.panel === "guild") renderProfile();
  });
  window.addEventListener(EDGE_DATA_CHANGED_EVENT, () => {
    if (!element("edge-profile").closest("[data-edge-panel]").classList.contains("hidden")) renderProfile();
  });
  loadLanguages();
}
