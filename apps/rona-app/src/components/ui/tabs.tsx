import { Tabs as BaseTabs } from "@base-ui/react/tabs";
import type { ComponentProps } from "react";
import { cn } from "@/lib/utils";

export const Tabs = BaseTabs.Root;

export function TabsList({ className, ...props }: ComponentProps<typeof BaseTabs.List>) {
  return (
    <BaseTabs.List
      className={cn("flex border-b border-zinc-800 bg-zinc-950/60", className)}
      {...props}
    />
  );
}

export function TabsTrigger({ className, ...props }: ComponentProps<typeof BaseTabs.Tab>) {
  return (
    <BaseTabs.Tab
      className={cn(
        "flex-1 cursor-pointer border-b-2 border-transparent px-2 py-2 text-xs font-medium text-zinc-400 transition-colors hover:text-zinc-200 data-[selected]:border-blue-500 data-[selected]:text-zinc-100",
        className
      )}
      {...props}
    />
  );
}

export function TabsContent({ className, ...props }: ComponentProps<typeof BaseTabs.Panel>) {
  return <BaseTabs.Panel className={cn("flex-1 overflow-y-auto p-2", className)} {...props} />;
}
