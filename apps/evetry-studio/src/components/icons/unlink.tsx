import { baseIconProps, type IconProps } from "./types";

export function UnlinkIcon({
  size = 16,
  strokeWidth = 1.8,
  filled = false,
  className,
  ...props
}: IconProps) {
  return (
    <svg {...baseIconProps(size, strokeWidth, filled)} className={className} {...props}>
      <path d="M15 7l1.5-1.5a4 4 0 0 1 5.7 5.7L20.7 12.7M9 17l-1.5 1.5a4 4 0 0 1-5.7-5.7l1.5-1.5M4 4l16 16" />
    </svg>
  );
}
