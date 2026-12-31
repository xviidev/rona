import { baseIconProps, type IconProps } from "./types";

export function TextAlignRightIcon({
  size = 16,
  strokeWidth = 1.8,
  filled = false,
  className,
  ...props
}: IconProps) {
  return (
    <svg {...baseIconProps(size, strokeWidth, filled)} className={className} {...props}>
      <path d="M3 3H21" />
      <path d="M13 9H21" />
      <path d="M3 15H21" />
      <path d="M13 21H21" />
    </svg>
  );
}
