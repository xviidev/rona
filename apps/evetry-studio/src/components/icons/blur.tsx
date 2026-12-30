import { baseIconProps, type IconProps } from "./types";

export function BlurIcon({
  size = 16,
  strokeWidth = 1.8,
  filled = false,
  className,
  ...props
}: IconProps) {
  return (
    <svg {...baseIconProps(size, strokeWidth, filled)} className={className} {...props}>
      <path d="M12 3.5c3.5 4.2 6.5 7.4 6.5 11a6.5 6.5 0 1 1-13 0c0-3.6 3-6.8 6.5-11Z" /><path d="M9.5 14.5a2.5 2.5 0 0 0 2.5 2.5" />
    </svg>
  );
}
