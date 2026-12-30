import { baseIconProps, type IconProps } from "./types";

export function ColorIcon({
  size = 16,
  strokeWidth = 1.8,
  filled = false,
  className,
  ...props
}: IconProps) {
  return (
    <svg {...baseIconProps(size, strokeWidth, filled)} className={className} {...props}>
      <path d="M4 4h6v14a3 3 0 0 1-6 0V4Z" /><path d="M10 9l4.5-2.6 3 5.2L10 16" /><path d="M10 16l7.8-2.1 1.5 5.8L9 21" /><circle cx="7" cy="18" r=".75" />
    </svg>
  );
}
