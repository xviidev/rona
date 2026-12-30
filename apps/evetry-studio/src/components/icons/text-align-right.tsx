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
      <path d="M4 6h16M10 10h10M6 14h14M12 18h8" />
    </svg>
  );
}
