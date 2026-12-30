import { baseIconProps, type IconProps } from "./types";

export function UnderlineIcon({
  size = 16,
  strokeWidth = 1.8,
  filled = false,
  className,
  ...props
}: IconProps) {
  return (
    <svg {...baseIconProps(size, strokeWidth, filled)} className={className} {...props}>
      <path d="M7 4v7a5 5 0 0 0 10 0V4M5 20h14" />
    </svg>
  );
}
