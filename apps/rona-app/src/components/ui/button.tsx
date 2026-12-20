import { Button as BaseButton } from "@base-ui/react/button";
import { cva, type VariantProps } from "class-variance-authority";
import type { ComponentProps, ReactNode } from "react";
import { cn } from "@/lib/utils";

/**
 * Tombol standar Rona — port 1:1 dari `crates/rona-app/src/components/button.rs`
 * menggunakan `@base-ui/react/button`.
 */
const buttonVariants = cva(
  "inline-flex shrink-0 cursor-pointer items-center justify-center gap-1.5 whitespace-nowrap rounded-[7px] font-medium transition-colors duration-100 focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-[#4f46e5] disabled:pointer-events-none disabled:opacity-40 select-none",
  {
    variants: {
      variant: {
        default:
          "border border-[#202026] bg-[#18181c] text-[#fafafa] hover:bg-[#1e1e24] active:bg-[#25252e]",
        secondary:
          "border border-[#202026] bg-[#18181c] text-[#fafafa] hover:bg-[#1e1e24] active:bg-[#25252e]",
        primary:
          "border border-[#4338ca] bg-[#4f46e5] font-semibold text-white hover:bg-[#4338ca] active:bg-[#4338ca]",
        danger:
          "border border-[#94343c] bg-[#561e23] font-semibold text-[#ffdce0] hover:bg-[#74262d] active:bg-[#74262d]",
        ghost:
          "border border-transparent bg-transparent text-[#fafafa] hover:bg-[#1e1e24] active:bg-[#25252e]",
        active:
          "border border-[#202026] bg-[#25252e] text-[#818cf8] hover:bg-[#25252e]",
        subtle:
          "rounded-[4px] border border-[#202026] bg-[#16161a] text-[#8a8a93] hover:bg-[#2a2a34] hover:text-[#fafafa]",
      },
      size: {
        sm: "h-6 px-2 text-[11.5px]",
        default: "h-[30px] px-3 text-[12.5px]",
        lg: "h-9 px-4 text-[13.5px]",
        subtle: "h-5 min-w-[40px] px-[7px] text-[10.5px] font-normal",
        icon: "h-[30px] w-[30px] p-0",
        "icon-sm": "h-6 w-6 p-0",
        "icon-lg": "h-9 w-9 p-0",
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

/** Tombol aksi kompak / subtle di header `PanelSection` (`subtle_button`: tinggi 20px, radius 4px). */
export function SubtleButton({
  className,
  children,
  ...props
}: ComponentProps<typeof BaseButton>) {
  return (
    <BaseButton
      className={cn(buttonVariants({ variant: "subtle", size: "subtle" }), className)}
      {...props}
    >
      {children}
    </BaseButton>
  );
}

/** Tombol pil toggle selebar kolom (`pill_toggle`: tinggi 26px, radius 4px). */
export function PillToggle({
  active,
  className,
  children,
  ...props
}: ComponentProps<typeof BaseButton> & { active: boolean }) {
  return (
    <BaseButton
      aria-pressed={active}
      className={cn(
        "inline-flex h-[26px] w-full cursor-pointer items-center justify-center gap-1.5 rounded-[4px] border px-2 text-[11px] font-normal transition-colors duration-100 select-none disabled:pointer-events-none disabled:opacity-40",
        active
          ? "border-[#4338ca] bg-[#4f46e5] text-white"
          : "border-[#202026] bg-[#16161a] text-[#fafafa] hover:bg-[#1e1e24]",
        className
      )}
      {...props}
    >
      {children}
    </BaseButton>
  );
}

/** Tombol ikon kotak (`icon_button`: Small 24px / Medium 30px / Large 36px, aktif `#25252e` + `#818cf8`). */
export function IconButton({
  active = false,
  size = "default",
  className,
  children,
  ...props
}: Omit<ComponentProps<typeof BaseButton>, "children"> & {
  active?: boolean;
  size?: "sm" | "default" | "lg";
  children: ReactNode;
}) {
  const sizeCls =
    size === "sm" ? "h-6 w-6" : size === "lg" ? "h-9 w-9" : "h-[30px] w-[30px]";
  return (
    <BaseButton
      aria-pressed={active}
      className={cn(
        "inline-flex shrink-0 cursor-pointer items-center justify-center rounded-[7px] transition-colors duration-100 select-none disabled:pointer-events-none disabled:opacity-40",
        sizeCls,
        active
          ? "bg-[#25252e] text-[#818cf8]"
          : "bg-transparent text-[#fafafa] hover:bg-[#1e1e24] active:bg-[#25252e]",
        className
      )}
      {...props}
    >
      {children}
    </BaseButton>
  );
}
