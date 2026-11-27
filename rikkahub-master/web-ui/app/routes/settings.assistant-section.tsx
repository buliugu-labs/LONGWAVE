import { Navigate, useParams } from "react-router";

import { AssistantBasicSection } from "~/components/assistant-settings/basic";
import { AssistantExtensionsSection } from "~/components/assistant-settings/extensions";
import { AssistantLocalToolsSection } from "~/components/assistant-settings/local-tools";
import { AssistantMemorySection } from "~/components/assistant-settings/memory";
import { AssistantPromptSection } from "~/components/assistant-settings/prompt";
import { SectionShell, assistantSectionPath } from "~/components/assistant-settings/shell";
import { useAssistantEditor } from "~/lib/assistant-editor";
import { useTranslation } from "react-i18next";

const SECTIONS = ["basic", "prompt", "extensions", "memory", "local_tools"] as const;
type SectionId = (typeof SECTIONS)[number];

function isSection(value: string | undefined): value is SectionId {
  return SECTIONS.some((section) => section === value);
}

export default function AssistantSectionPage() {
  const { t } = useTranslation();
  const { assistantId, section } = useParams<{ assistantId: string; section: string }>();
  const editor = useAssistantEditor(assistantId);

  if (!assistantId || !isSection(section)) {
    return <Navigate to={assistantId ? assistantSectionPath(assistantId) : "/settings"} replace />;
  }
  if (!editor.assistant) {
    return <Navigate to="/settings" replace />;
  }

  return (
    <SectionShell assistantId={assistantId} title={t(`assistant_page.tab_${section}`)}>
      {section === "basic" && <AssistantBasicSection editor={editor} />}
      {section === "prompt" && <AssistantPromptSection editor={editor} />}
      {section === "extensions" && <AssistantExtensionsSection editor={editor} />}
      {section === "memory" && <AssistantMemorySection editor={editor} />}
      {section === "local_tools" && <AssistantLocalToolsSection editor={editor} />}
    </SectionShell>
  );
}
