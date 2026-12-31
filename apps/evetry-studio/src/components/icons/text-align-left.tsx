import { baseIconProps, type IconProps } from "./types";

export function TextAlignLeftIcon({
  size = 16,
  strokeWidth = 1.8,
  filled = false,
  className,
  ...props
}: IconProps) {
  return (
    <svg {...baseIconProps(size, strokeWidth, filled)} className={className} {...props}>
      <path d="M3 3H21" />
      <path d="M3 9H11" />
      <path d="M3 15H21" />
      <path d="M3 21H11" />
    </svg>
  );
}
