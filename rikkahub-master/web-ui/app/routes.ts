import { type RouteConfig, index, route } from "@react-router/dev/routes";

export default [index("routes/home.tsx"), route("c/:id", "routes/c.$id.tsx"), route("settings", "routes/settings.tsx"), route("settings/assistants/:assistantId", "routes/settings.assistant.tsx"), route("settings/assistants/:assistantId/:section", "routes/settings.assistant-section.tsx")] satisfies RouteConfig;
