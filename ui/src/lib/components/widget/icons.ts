// Les icônes qu'un widget peut nommer (brique `icon`). À garder égal à
// `ICONS` de crates/hubio-core/src/widget.rs : le cœur refuse les autres.
import type { Component } from 'svelte';
import ActivityIcon from '@lucide/svelte/icons/activity';
import AlarmClockIcon from '@lucide/svelte/icons/alarm-clock';
import ArrowDownIcon from '@lucide/svelte/icons/arrow-down';
import ArrowRightIcon from '@lucide/svelte/icons/arrow-right';
import ArrowUpIcon from '@lucide/svelte/icons/arrow-up';
import BellIcon from '@lucide/svelte/icons/bell';
import BookOpenIcon from '@lucide/svelte/icons/book-open';
import BriefcaseIcon from '@lucide/svelte/icons/briefcase';
import CalendarIcon from '@lucide/svelte/icons/calendar';
import CheckIcon from '@lucide/svelte/icons/check';
import CircleIcon from '@lucide/svelte/icons/circle';
import CircleCheckIcon from '@lucide/svelte/icons/circle-check';
import ClockIcon from '@lucide/svelte/icons/clock';
import CloudIcon from '@lucide/svelte/icons/cloud';
import CloudRainIcon from '@lucide/svelte/icons/cloud-rain';
import CloudSunIcon from '@lucide/svelte/icons/cloud-sun';
import CloudMoonIcon from '@lucide/svelte/icons/cloud-moon';
import CloudSnowIcon from '@lucide/svelte/icons/cloud-snow';
import CloudLightningIcon from '@lucide/svelte/icons/cloud-lightning';
import CloudDrizzleIcon from '@lucide/svelte/icons/cloud-drizzle';
import CloudFogIcon from '@lucide/svelte/icons/cloud-fog';
import CloudSunRainIcon from '@lucide/svelte/icons/cloud-sun-rain';
import SnowflakeIcon from '@lucide/svelte/icons/snowflake';
import UmbrellaIcon from '@lucide/svelte/icons/umbrella';
import SunriseIcon from '@lucide/svelte/icons/sunrise';
import DropletsIcon from '@lucide/svelte/icons/droplets';
import CoffeeIcon from '@lucide/svelte/icons/coffee';
import DropletIcon from '@lucide/svelte/icons/droplet';
import DumbbellIcon from '@lucide/svelte/icons/dumbbell';
import FileTextIcon from '@lucide/svelte/icons/file-text';
import FlagIcon from '@lucide/svelte/icons/flag';
import FlameIcon from '@lucide/svelte/icons/flame';
import Gamepad2Icon from '@lucide/svelte/icons/gamepad-2';
import GiftIcon from '@lucide/svelte/icons/gift';
import GlobeIcon from '@lucide/svelte/icons/globe';
import HeartIcon from '@lucide/svelte/icons/heart';
import HouseIcon from '@lucide/svelte/icons/house';
import LeafIcon from '@lucide/svelte/icons/leaf';
import ListChecksIcon from '@lucide/svelte/icons/list-checks';
import MailIcon from '@lucide/svelte/icons/mail';
import MapPinIcon from '@lucide/svelte/icons/map-pin';
import MoonIcon from '@lucide/svelte/icons/moon';
import MusicIcon from '@lucide/svelte/icons/music';
import PackageIcon from '@lucide/svelte/icons/package';
import PencilIcon from '@lucide/svelte/icons/pencil';
import PhoneIcon from '@lucide/svelte/icons/phone';
import PlaneIcon from '@lucide/svelte/icons/plane';
import PlayIcon from '@lucide/svelte/icons/play';
import PlusIcon from '@lucide/svelte/icons/plus';
import RepeatIcon from '@lucide/svelte/icons/repeat';
import ShoppingCartIcon from '@lucide/svelte/icons/shopping-cart';
import SparklesIcon from '@lucide/svelte/icons/sparkles';
import StarIcon from '@lucide/svelte/icons/star';
import SunIcon from '@lucide/svelte/icons/sun';
import SunsetIcon from '@lucide/svelte/icons/sunset';
import TargetIcon from '@lucide/svelte/icons/target';
import ThermometerIcon from '@lucide/svelte/icons/thermometer';
import TimerIcon from '@lucide/svelte/icons/timer';
import TrainIcon from '@lucide/svelte/icons/train';
import TrendingDownIcon from '@lucide/svelte/icons/trending-down';
import TrendingUpIcon from '@lucide/svelte/icons/trending-up';
import TrophyIcon from '@lucide/svelte/icons/trophy';
import UsersIcon from '@lucide/svelte/icons/users';
import UtensilsIcon from '@lucide/svelte/icons/utensils';
import WalletIcon from '@lucide/svelte/icons/wallet';
import WindIcon from '@lucide/svelte/icons/wind';
import XIcon from '@lucide/svelte/icons/x';
import ZapIcon from '@lucide/svelte/icons/zap';

// eslint-disable-next-line @typescript-eslint/no-explicit-any
export const ICONES: Record<string, Component<any>> = {
	'activity': ActivityIcon,
	'alarm-clock': AlarmClockIcon,
	'arrow-down': ArrowDownIcon,
	'arrow-right': ArrowRightIcon,
	'arrow-up': ArrowUpIcon,
	'bell': BellIcon,
	'book-open': BookOpenIcon,
	'briefcase': BriefcaseIcon,
	'calendar': CalendarIcon,
	'check': CheckIcon,
	'circle': CircleIcon,
	'circle-check': CircleCheckIcon,
	'clock': ClockIcon,
	'cloud': CloudIcon,
	'cloud-rain': CloudRainIcon,
	'cloud-sun': CloudSunIcon,
	'cloud-moon': CloudMoonIcon,
	'cloud-snow': CloudSnowIcon,
	'cloud-lightning': CloudLightningIcon,
	'cloud-drizzle': CloudDrizzleIcon,
	'cloud-fog': CloudFogIcon,
	'cloud-sun-rain': CloudSunRainIcon,
	'snowflake': SnowflakeIcon,
	'umbrella': UmbrellaIcon,
	'sunrise': SunriseIcon,
	'droplets': DropletsIcon,
	'coffee': CoffeeIcon,
	'droplet': DropletIcon,
	'dumbbell': DumbbellIcon,
	'file-text': FileTextIcon,
	'flag': FlagIcon,
	'flame': FlameIcon,
	'gamepad-2': Gamepad2Icon,
	'gift': GiftIcon,
	'globe': GlobeIcon,
	'heart': HeartIcon,
	'house': HouseIcon,
	'leaf': LeafIcon,
	'list-checks': ListChecksIcon,
	'mail': MailIcon,
	'map-pin': MapPinIcon,
	'moon': MoonIcon,
	'music': MusicIcon,
	'package': PackageIcon,
	'pencil': PencilIcon,
	'phone': PhoneIcon,
	'plane': PlaneIcon,
	'play': PlayIcon,
	'plus': PlusIcon,
	'repeat': RepeatIcon,
	'shopping-cart': ShoppingCartIcon,
	'sparkles': SparklesIcon,
	'star': StarIcon,
	'sun': SunIcon,
	'sunset': SunsetIcon,
	'target': TargetIcon,
	'thermometer': ThermometerIcon,
	'timer': TimerIcon,
	'train': TrainIcon,
	'trending-down': TrendingDownIcon,
	'trending-up': TrendingUpIcon,
	'trophy': TrophyIcon,
	'users': UsersIcon,
	'utensils': UtensilsIcon,
	'wallet': WalletIcon,
	'wind': WindIcon,
	'x': XIcon,
	'zap': ZapIcon,
};
