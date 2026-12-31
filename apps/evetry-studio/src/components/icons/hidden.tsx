import { baseIconProps, type IconProps } from "./types";

export function HiddenIcon({
  size = 16,
  strokeWidth = 1.8,
  filled = false,
  className,
  ...props
}: IconProps) {
  return (
    <svg {...baseIconProps(size, strokeWidth, filled)} className={className} {...props}>
      <path d="M22 8C22 8 18 14 12 14C6 14 2 8 2 8" />
      <path d="M15 13.5L16.5 16" />
      <path d="M20 11L22 13" />
      <path d="M2 13L4 11" />
      <path d="M9 13.5L7.5 16" />
    </svg>
  );
}
