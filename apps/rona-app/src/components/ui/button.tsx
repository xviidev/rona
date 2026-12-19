import { Button as BaseButton } from "@base-ui/react/button";
import { cva, type VariantProps } from "class-variance-authority";
import type { ComponentProps } from "react";
import { cn } from "@/lib/utils";

const buttonVariants = cva(
  "inline-flex items-center justify-center gap-1.5 whitespace-nowrap rounded-md text-xs font-medium transition-colors focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-blue-500 disabled:pointer-events-none disabled:opacity-40 cursor-pointer",
  {
    variants: {
      variant: {
        default: "bg-zinc-800 text-zinc-100 border border-zinc-700 hover:bg-zinc-700",
        primary: "bg-blue-600 text-white border border-blue-500 hover:bg-blue-500",
        danger: "bg-rose-950/60 text-rose-200 border border-rose-800/70 hover:bg-rose-900/70",
        ghost: "text-zinc-300 hover:bg-zinc-800 hover:text-zinc-100",
        active: "bg-blue-600/25 text-blue-300 border border-blue-500/70 hover:bg-blue-600/35",
      },
      size: {
        default: "h-7 px-2.5",
        sm: "h-6 px-2 text-[11px]",
        icon: "h-7 w-7",
      },
    },
    defaultVariants: {
      variant: "default",
      size: "default",
    },
  }
);

export interface ButtonProps
  extends ComponentProps<typeof BaseButton>,
    VariantProps<typeof buttonVariants> {}

export function Button({ className, variant, size, ...props }: ButtonProps) {
  return (
    <BaseButton
      className={cn(buttonVariants({ variant, size }), className)}
      {...props}
    />
  );
}
