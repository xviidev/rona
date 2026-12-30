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
      <path d="M4 6h16M7 10h10M4 14h16M8 18h8" />
    </svg>
  );
}
