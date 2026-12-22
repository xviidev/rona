import { Button as AriaButton, type ButtonProps as AriaButtonProps } from "react-aria-components";
import { cva, type VariantProps } from "class-variance-authority";
import type { MouseEventHandler, ReactNode } from "react";
import { cn } from "@/lib/utils";

/**
 * Tombol standar Rona berbasis `react-aria-components` dengan gaya minimalis monokrom.
 */
const buttonVariants = cva(
  "inline-flex shrink-0 cursor-pointer items-center justify-center gap-1.5 whitespace-nowrap rounded-[6px] font-medium tracking-[-0.005em] transition-colors duration-100 outline-none data-[focus-visible]:ring-1 data-[focus-visible]:ring-white/40 data-[disabled]:pointer-events-none data-[disabled]:opacity-35 select-none",
  {
    variants: {
      variant: {
        default:
          "border border-[#23232a] bg-[#17171b] text-[#f4f4f5] data-[hovered]:border-[#32323b] data-[hovered]:bg-[#1d1d22] data-[pressed]:bg-[#25252c]",
        secondary:
          "border border-[#23232a] bg-[#17171b] text-[#e4e4e7] data-[hovered]:border-[#32323b] data-[hovered]:bg-[#1d1d22] data-[pressed]:bg-[#25252c]",
        primary:
          "border border-white/15 bg-[#f4f4f5] font-medium text-[#09090b] data-[hovered]:bg-white data-[pressed]:bg-[#e4e4e7]",
        danger:
          "border border-red-500/25 bg-red-950/50 font-medium text-red-200 data-[hovered]:border-red-400/40 data-[hovered]:bg-red-900/50",
        ghost:
          "border border-transparent bg-transparent text-[#a1a1aa] data-[hovered]:bg-[#1d1d22] data-[hovered]:text-[#f4f4f5] data-[pressed]:bg-[#25252c]",
        active:
          "border border-[#32323b] bg-[#25252c] text-[#f4f4f5] data-[hovered]:bg-[#2c2c35]",
        subtle:
          "rounded-[4px] border border-[#23232a] bg-[#141418] text-[#8a8a93] data-[hovered]:border-[#32323b] data-[hovered]:bg-[#1d1d22] data-[hovered]:text-[#f4f4f5]",
      },
      size: {
        sm: "h-6 px-2 text-[11px]",
        default: "h-7 px-2.5 text-[12px]",
        lg: "h-8 px-3.5 text-[12.5px]",
        subtle: "h-5 min-w-[38px] px-1.5 text-[10.5px] font-normal",
        icon: "h-7 w-7 p-0",
        "icon-sm": "h-6 w-6 p-0",
        "icon-lg": "h-8 w-8 p-0",
      },
    },
    defaultVariants: {
      variant: "default",
      size: "default",
    },
  }
);

export interface ButtonProps
  extends Omit<AriaButtonProps, "className" | "children" | "onClick">,
    VariantProps<typeof buttonVariants> {
  className?: string;
  children?: ReactNode;
  disabled?: boolean;
  title?: string;
  onClick?: MouseEventHandler<HTMLButtonElement>;
}

export function Button({
  className,
  variant,
  size,
  disabled,
  isDisabled,
  onClick,
  onPress,
  title,
  ...props
}: ButtonProps) {
  return (
    <AriaButton
      isDisabled={isDisabled ?? disabled}
      onPress={(e) => {
        onPress?.(e);
        if (onClick && !onPress) {
          onClick(e as unknown as React.MouseEvent<HTMLButtonElement>);
        }
      }}
      aria-label={props["aria-label"] ?? (typeof props.children === "string" ? undefined : title)}
      className={cn(buttonVariants({ variant, size }), className)}
      {...(title ? ({ title } as Record<string, unknown>) : {})}
      {...props}
    />
  );
}

/** Tombol aksi kompak / subtle di header `PanelSection` (tinggi 20px, radius 4px). */
export function SubtleButton({ className, children, ...props }: ButtonProps) {
  return (
    <Button variant="subtle" size="subtle" className={className} {...props}>
      {children}
    </Button>
  );
}

/** Tombol pil toggle selebar kolom (tinggi 26px, radius 4px). */
export function PillToggle({
  active,
  className,
  children,
  ...props
}: ButtonProps & { active: boolean }) {
  return (
    <Button
      aria-pressed={active}
      className={cn(
        "h-[26px] w-full rounded-[4px] border px-2 text-[11px] font-normal",
        active
          ? "border-white/20 bg-[#f4f4f5] font-medium text-[#09090b] data-[hovered]:bg-white"
          : "border-[#23232a] bg-[#141418] text-[#a1a1aa] data-[hovered]:border-[#32323b] data-[hovered]:bg-[#1d1d22] data-[hovered]:text-[#f4f4f5]",
        className
      )}
      {...props}
    >
      {children}
    </Button>
  );
}

/** Tombol ikon kotak monokrom. */
export function IconButton({
  active = false,
  size = "default",
  className,
  children,
  ...props
}: Omit<ButtonProps, "size"> & {
  active?: boolean;
  size?: "sm" | "default" | "lg";
}) {
  const sizeCls = size === "sm" ? "h-6 w-6" : size === "lg" ? "h-8 w-8" : "h-7 w-7";
  return (
    <Button
      variant={active ? "active" : "ghost"}
      aria-pressed={active}
      className={cn("rounded-[6px] p-0", sizeCls, className)}
      {...props}
    >
      {children}
    </Button>
  );
}
