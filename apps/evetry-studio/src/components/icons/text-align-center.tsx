import { baseIconProps, type IconProps } from "./types";

export function TextAlignCenterIcon({
  size = 16,
  strokeWidth = 1.8,
  filled = false,
  className,
  ...props
}: IconProps) {
  return (
    <svg {...baseIconProps(size, strokeWidth, filled)} className={className} {...props}>
      <path d="M3 3H21" />
      <path d="M8 9H16" />
      <path d="M3 15H21" />
      <path d="M8 21H16" />
    </svg>
  );
}
