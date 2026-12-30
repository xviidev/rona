import { baseIconProps, type IconProps } from "./types";

export function SelectIcon({
  size = 16,
  strokeWidth = 1.8,
  filled = false,
  className,
  ...props
}: IconProps) {
  return (
    <svg {...baseIconProps(size, strokeWidth, filled)} className={className} {...props}>
      <path d="M6 3l12 9-5.5 1.2L9.5 19 6 3Z" />
    </svg>
  );
}
