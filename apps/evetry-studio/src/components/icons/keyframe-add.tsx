import { baseIconProps, type IconProps } from "./types";

export function KeyframeAddIcon({
  size = 16,
  strokeWidth = 1.8,
  filled = false,
  className,
  ...props
}: IconProps) {
  return (
    <svg {...baseIconProps(size, strokeWidth, filled)} className={className} {...props}>
      <path d="M12 3l7.5 7.5L12 18l-7.5-7.5L12 3Z" /><path d="M12 7.5v6M9 10.5h6" />
    </svg>
  );
}
