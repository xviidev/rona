import { baseIconProps, type IconProps } from "./types";

export function KeyframeIcon({
  size = 12,
  strokeWidth = 1.8,
  filled = false,
  className,
  ...props
}: IconProps) {
  return (
    <svg {...baseIconProps(size, strokeWidth, filled)} className={className} {...props}>
      <path d="M12 3.25L20.75 12L12 20.75L3.25 12L12 3.25Z" />
    </svg>
  );
}
