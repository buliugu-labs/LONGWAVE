import { type RouteConfig, index, route } from "@react-router/dev/routes";

export default [
  index("routes/home.tsx"),
  route("c/:id", "routes/c.$id.tsx"),
  route("settings", "routes/settings.tsx"),
  route("settings/providers", "routes/settings.providers.tsx"),
  route("settings/providers/:providerId", "routes/settings.provider-detail.tsx"),
  route("settings/models", "routes/settings.models.tsx"),
  route("settings/search", "routes/settings.search.tsx"),
  route("settings/speech", "routes/settings.speech.tsx"),
  route("settings/assistants", "routes/settings.assistants.tsx"),
  route("settings/backup", "routes/settings.backup.tsx"),
  route("settings/account", "routes/settings.account.tsx"),
  route("settings/theme", "routes/settings.theme.tsx"),
  route("settings/prefs", "routes/settings.prefs.tsx"),
  route("settings/about", "routes/settings.about.tsx"),
  route("settings/assistants/:assistantId", "routes/settings.assistant.tsx"),
  route("settings/assistants/:assistantId/:section", "routes/settings.assistant-section.tsx"),
] satisfies RouteConfig;
