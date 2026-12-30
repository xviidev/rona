import { baseIconProps, type IconProps } from "./types";

export function SplitIcon({
  size = 16,
  strokeWidth = 1.8,
  filled = false,
  className,
  ...props
}: IconProps) {
  return (
    <svg {...baseIconProps(size, strokeWidth, filled)} className={className} {...props}>
      <circle cx="6" cy="7" r="2.5" /><circle cx="6" cy="17" r="2.5" /><path d="M8.1 8.4L19 18M8.1 15.6L19 6" />
    </svg>
  );
}
