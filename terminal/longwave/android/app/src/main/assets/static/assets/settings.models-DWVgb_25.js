import{w as h,r as x,j as t}from"./index-B-MSoLwq.js";import{t as _}from"./index-Da4169u4.js";import{c as r,R as m,d as f,e as y}from"./controls-DQ85Rs-h.js";import{S as v}from"./menu-DjMVhYM9.js";import{u as b,S as j}from"./swipe-track-C93xRj-x.js";import{S as p}from"./assistant-editor-c0QrqDnt.js";import{a as w,p as k}from"./settings-patch-C3Bw8uBO.js";import{u as S}from"./terminal-mode-ANu3VkCt.js";import{u as g,a as P,m as T}from"./button-DCIVE9Lz.js";import"./api-DnCHUnYo.js";import{R as M}from"./rotate-ccw-k96bqHwr.js";import"./select-ffKAkVLL.js";import"./chevron-down-B2tLhWPu.js";import"./check-BYZWXYNC.js";import"./index-DiOPYrfO.js";import"./index-BP8Jh2th.js";import"./switch-BVFcbVD9.js";import"./index-DmNptpJg.js";import"./index-YQIcdFaZ.js";import"./settings-zoom-C2ScsAhL.js";import"./arrow-left-DWPu1xg7.js";const N=`I will give you some dialogue content in the \`<content>\` block.
You need to summarize the conversation between user and assistant into a short title.
1. The title language should be consistent with the user's primary language
2. Do not use punctuation or other special symbols
3. Reply directly with the title
4. Summarize using {locale} language
5. The title should not exceed 10 characters

<content>
{content}
</content>`,R=`I will provide you with some chat content in the \`<content>\` block, including conversations between the User and the AI assistant.
You need to act as the **User** to reply to the assistant, generating 3~5 appropriate and contextually relevant responses to help the assistant improve its answers.

Rules:
1. Reply directly with suggestions, do not add any formatting, and separate suggestions with newlines, no need to add markdown list formats.
2. Use {locale} language.
3. Ensure each suggestion is valid.
4. Each suggestion should not exceed 10 characters.
5. Imitate the user's previous conversational style.
6. Act as a User, not an Assistant!

<content>
{content}
</content>`,C=`You are a translation expert, skilled in translating various languages, and maintaining accuracy, faithfulness, and elegance in translation.
Next, I will send you text. Please translate it into {target_lang}, and return the translation result directly, without adding any explanations or other content.

Please translate the <source_text> section:

<source_text>
{source_text}
</source_text>`,I=`You are an OCR assistant.

Extract all visible text from the image and also describe any non-text elements (icons, shapes, arrows, objects, symbols, or emojis).

For each element, specify:
- The exact text (for text) or a short description (for non-text).
- For document-type content, please use markdown and latex format.
- If there are objects like buildings or characters, try to identify who they are.
- Its approximate position in the image (e.g., 'top left', 'center right', 'bottom middle').
- Its spatial relationship to nearby elements (e.g., 'above', 'below', 'next to', 'on the left of').

Keep the original reading order and layout structure as much as possible.
Do not interpret or translate—only transcribe and describe what is visually present.`,A=[{key:"titlePrompt",defaultPrompt:N,placeholderHint:"{content} {locale}"},{key:"suggestionPrompt",defaultPrompt:R,placeholderHint:"{content} {locale}"},{key:"translatePrompt",defaultPrompt:C,placeholderHint:"{source_text} {target_lang}"},{key:"ocrPrompt",defaultPrompt:I,placeholderHint:""}],se=h(function(){S();const{t:s}=g(),a=P(e=>e.settings),[i,c]=x.useState("model"),d=b({count:2,active:i==="model"?0:1,onSwipe:e=>c(e===0?"model":"prompt")});if(!a)return null;const n=async e=>{try{await w(e)}catch(u){_.error(k(u,s("settings_page.save_failed")))}};return t.jsxs(v,{title:s("settings_page.entry_models"),children:[t.jsx("div",{className:"flex gap-8 overflow-x-auto [scrollbar-width:none] [&::-webkit-scrollbar]:hidden",children:["model","prompt"].map(e=>t.jsxs("button",{type:"button",className:"relative shrink-0 whitespace-nowrap px-3 py-2 text-sm transition-colors "+(i===e?"text-foreground":"text-muted-foreground hover:text-foreground"),onClick:()=>c(e),children:[s(`settings_page.models_tab_${e}`),i===e&&t.jsx(T.span,{layoutId:"tab-underline-models",className:"absolute inset-x-1 bottom-0 h-[2px] rounded-full bg-primary",transition:{type:"spring",stiffness:550,damping:42}})]},e))}),t.jsxs(j,{swipe:d,children:[t.jsxs("div",{className:"space-y-4",children:[t.jsxs("div",{className:"space-y-1",children:[t.jsx(l,{label:s("settings_page.default_chat_model"),description:s("settings_page.default_chat_model_desc"),children:t.jsx(r,{value:a.chatModelId,type:"CHAT",onPatch:e=>n({chatModelId:e})})}),t.jsx(l,{label:s("settings_page.fast_model"),description:s("settings_page.fast_model_desc"),children:t.jsx(r,{value:a.fastModelId,type:"CHAT",onPatch:e=>n({fastModelId:e})})}),t.jsx(m,{label:s("settings_page.fast_model_thinking"),value:String(a.fastModelReasoningLevel??"auto"),onChange:e=>{n({fastModelReasoningLevel:e})}}),t.jsx(l,{label:s("settings_page.memory_model"),description:s("settings_page.memory_model_desc"),children:t.jsx(r,{value:a.memoryModelId??null,type:"CHAT",allowClear:!0,clearLabel:s("settings_page.follow_default"),onPatch:e=>n({memoryModelId:e})})}),t.jsx(m,{label:s("settings_page.memory_model_thinking"),value:String(a.memoryModelReasoningLevel??"auto"),onChange:e=>{n({memoryModelReasoningLevel:e})}}),t.jsx(l,{label:s("settings_page.image_model"),description:s("settings_page.image_model_desc"),children:t.jsx(r,{value:a.imageGenerationModelId,type:"IMAGE",allowClear:!0,onPatch:e=>n({imageGenerationModelId:e})})}),t.jsx(l,{label:s("settings_page.translate_model"),description:s("settings_page.translate_model_desc"),children:t.jsx(r,{value:a.translateModeId,type:"CHAT",onPatch:e=>n({translateModeId:e})})}),t.jsx(l,{label:s("settings_page.ocr_model"),description:s("settings_page.ocr_model_desc"),children:t.jsx(r,{value:a.ocrModelId,type:"CHAT",onPatch:e=>n({ocrModelId:e})})})]}),t.jsxs("div",{className:"space-y-1",children:[t.jsx(p,{label:s("settings_page.auto_title"),description:s("settings_page.auto_title_desc"),checked:a.enableAutoTitle!==!1,onCheckedChange:e=>{n({enableAutoTitle:e})}}),t.jsx(p,{label:s("settings_page.auto_suggestion"),description:s("settings_page.auto_suggestion_desc"),checked:a.enableSuggestion!==!1,onCheckedChange:e=>{n({enableSuggestion:e})}})]})]}),t.jsxs("div",{className:"space-y-4",children:[t.jsx("div",{className:"space-y-4",children:A.map(e=>t.jsx(E,{slot:e,settings:a,patch:n},e.key))}),t.jsx("div",{children:t.jsx(f,{label:s("settings_page.translate_thinking_budget"),value:String(a.translateThinkingBudget??0),options:[{value:"0",label:s("settings_page.thinking_off")},{value:"-1",label:"auto"},...y.filter(e=>!["off","auto"].includes(e)).map(e=>({value:String({low:1e3,medium:2e3,high:8e3,xhigh:16e3,max:32e3}[e]??0),label:e}))],onChange:e=>{n({translateThinkingBudget:Number(e)})}})})]})]})]})});function l({label:o,description:s,children:a}){return t.jsxs("div",{children:[t.jsxs("div",{className:"px-4 pt-3",children:[t.jsx("div",{className:"text-sm",children:o}),s&&t.jsx("div",{className:"mt-0.5 text-xs text-muted-foreground",children:s})]}),a]})}function E({slot:o,settings:s,patch:a}){const{t:i}=g(),c=o.key,d=s[c]??"",n=d.trim()===o.defaultPrompt.trim();return t.jsxs("div",{children:[t.jsxs("div",{className:"flex items-center justify-between px-4 pt-3",children:[t.jsxs("div",{className:"space-y-0.5",children:[t.jsx("div",{className:"text-sm",children:i(`settings_page.prompt_${o.key}`)}),o.placeholderHint&&t.jsx("div",{className:"font-mono text-xs text-muted-foreground",children:o.placeholderHint})]}),t.jsxs("div",{className:"flex items-center gap-1",children:[!n&&t.jsx("span",{className:"text-xs text-amber-600 dark:text-amber-400",children:i("settings_page.prompt_modified")}),t.jsx("button",{type:"button",title:i("settings_page.reset"),className:"rounded-lg p-1.5 text-muted-foreground hover:bg-accent",onClick:()=>{a({[o.key]:o.defaultPrompt})},children:t.jsx(M,{className:"size-4"})})]})]}),t.jsx("div",{className:"px-4 pb-3 pt-2",children:t.jsx("textarea",{className:"w-full rounded-none border-b border-[color:var(--lw-input-line)] bg-transparent px-3 py-2 text-sm outline-none hover:border-input focus-visible:border-primary",rows:6,defaultValue:d,onBlur:e=>{e.target.value!==d&&a({[o.key]:e.target.value})}},`${o.key}-${n}`)})]})}export{se as default};
