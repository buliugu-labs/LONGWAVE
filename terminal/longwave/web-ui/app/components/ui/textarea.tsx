import * as React from "react"

import { cn } from "~/lib/utils"

function Textarea({ className, ...props }: React.ComponentProps<"textarea">) {
  return (
    <textarea
      data-slot="textarea"
      className={cn(
        "border-b border-[color:var(--lw-input-line)] hover:border-input placeholder:text-muted-foreground aria-invalid:border-destructive flex field-sizing-content min-h-16 w-full rounded-none bg-transparent px-1 py-2 text-base shadow-none transition-colors outline-none focus-visible:border-primary disabled:cursor-not-allowed disabled:opacity-50 desk:text-sm",
        className
      )}
      {...props}
    />
  )
}

export { Textarea }
