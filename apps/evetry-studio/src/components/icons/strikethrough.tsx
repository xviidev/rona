import { baseIconProps, type IconProps } from "./types";

export function StrikethroughIcon({
  size = 16,
  strokeWidth = 1.8,
  filled = false,
  className,
  ...props
}: IconProps) {
  return (
    <svg {...baseIconProps(size, strokeWidth, filled)} className={className} {...props}>
      <path d="M4 12h16M16.5 7.5A3.5 3.5 0 0 0 12.8 5H10a3 3 0 0 0-.5 5.95M7.5 16.5A3.5 3.5 0 0 0 11 19h2.5a3 3 0 0 0 2.6-4.5" />
    </svg>
  );
}
