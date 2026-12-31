import { baseIconProps, type IconProps } from "./types";

export function AlignBottomEdgeIcon({
  size = 16,
  strokeWidth = 1.8,
  filled = false,
  className,
  ...props
}: IconProps) {
  return (
    <svg {...baseIconProps(size, strokeWidth, filled)} className={className} {...props}>
      <path d="M5 15L5 5C5 3.89543 5.89543 3 7 3L8 3C9.10457 3 10 3.89543 10 5L10 15C10 16.1046 9.10457 17 8 17H7C5.89543 17 5 16.1046 5 15Z" />
      <path d="M14 15L14 11C14 9.89543 14.8954 9 16 9L17 9C18.1046 9 19 9.89543 19 11V15C19 16.1046 18.1046 17 17 17H16C14.8954 17 14 16.1046 14 15Z" />
      <path d="M3 21H21" />
    </svg>
  );
}
