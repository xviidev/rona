import { baseIconProps, type IconProps } from "./types";

export function EyedropperIcon({
  size = 16,
  strokeWidth = 1.8,
  filled = false,
  className,
  ...props
}: IconProps) {
  return (
    <svg {...baseIconProps(size, strokeWidth, filled)} className={className} {...props}>
      <path d="M15 5l4 4M17.5 3.5a2.1 2.1 0 0 1 3 3L10 17l-4 1 1-4L17.5 3.5Z" /><path d="M4 20h4" />
    </svg>
  );
}
