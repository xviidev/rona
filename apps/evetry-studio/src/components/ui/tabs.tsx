import {
  Tab,
  TabList,
  TabPanel,
  Tabs as AriaTabs,
  type TabListProps,
  type TabPanelProps,
  type TabProps,
  type TabsProps,
} from "react-aria-components";
import { cn } from "@/lib/utils";

/**
 * Tabs Rona berbasis `react-aria-components` dengan garis aktif monokrom tipis.
 */
export function Tabs({ className, ...props }: TabsProps) {
  return <AriaTabs className={cn("flex flex-col", className)} {...props} />;
}

export function TabsList<T extends object>({ className, ...props }: TabListProps<T>) {
  return (
    <TabList
      className={cn(
        "flex items-center border-b border-[#1f1f25] bg-[#121215]",
        className
      )}
      {...props}
    />
  );
}

export function TabsTrigger({ className, ...props }: TabProps) {
  return (
    <Tab
      className={cn(
        "flex-1 cursor-pointer border-b-[1.5px] border-transparent px-2.5 py-2 text-center text-[11.5px] font-normal text-[#7e7e88] transition-colors outline-none data-[hovered]:text-[#d4d4d8] data-[selected]:border-[#f4f4f5] data-[selected]:font-medium data-[selected]:text-[#f4f4f5] data-[disabled]:cursor-not-allowed data-[disabled]:opacity-35",
        className
      )}
      {...props}
    />
  );
}

export function TabsContent({ className, ...props }: TabPanelProps) {
  return <TabPanel className={cn("min-h-0 flex-1 overflow-y-auto outline-none", className)} {...props} />;
}
