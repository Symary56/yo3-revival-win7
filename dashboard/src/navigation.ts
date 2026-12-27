import {
  Bot,
  CalendarDays,
  DatabaseBackup,
  FileWarning,
  Flag,
  LayoutDashboard,
  ListChecks,
  Megaphone,
  Settings2,
  ShieldCheck,
  Terminal,
  Ticket,
  Trophy,
  Users,
} from 'lucide-react'
import type { LucideIcon } from 'lucide-react'

export interface Destination {
  label: string
  path: string
  icon: LucideIcon
  group: '' | 'Players' | 'Duels & events' | 'Server'
  description: string
}

/** Every page: its place in the navigation and the heading it opens with. */
export const navigation: Destination[] = [
  {
    label: 'Overview',
    path: '/',
    icon: LayoutDashboard,
    group: '',
    description: 'How your server is doing right now.',
  },
  {
    label: 'Accounts',
    path: '/accounts',
    icon: Users,
    group: 'Players',
    description: 'Find players, open their accounts and send rewards.',
  },
  {
    label: 'Moderation',
    path: '/moderation',
    icon: ShieldCheck,
    group: 'Players',
    description: 'Who is banned, restricted or muted, and until when.',
  },
  {
    label: 'Reports',
    path: '/reports',
    icon: Flag,
    group: 'Players',
    description: 'Sent with /report in the game’s chat. The reported player is never told.',
  },
  {
    label: 'Invites & codes',
    path: '/invites',
    icon: Ticket,
    group: 'Players',
    description: 'Let new players sign up, and give BP with codes.',
  },
  {
    label: 'Events',
    path: '/events',
    icon: CalendarDays,
    group: 'Duels & events',
    description:
      'The Stadium lists these. Players enter from its lobby; prizes arrive by D-Mail when an event ends.',
  },
  {
    label: 'Championship',
    path: '/championship',
    icon: Trophy,
    group: 'Duels & events',
    description:
      'The map’s Tournament tile. At the start time up to 16 entrants are drawn into a single-day knockout; prizes arrive by D-Mail.',
  },
  {
    label: 'NPC language model',
    path: '/npcs',
    icon: Bot,
    group: 'Duels & events',
    description: 'Let an AI model play and talk for the NPCs you choose.',
  },
  {
    label: 'News & maintenance',
    path: '/news',
    icon: Megaphone,
    group: 'Server',
    description: 'Tell players what is new, and plan downtime.',
  },
  {
    label: 'Backups',
    path: '/backups',
    icon: DatabaseBackup,
    group: 'Server',
    description:
      'Snapshots on this server. Keep a copy elsewhere too, in case the machine is lost.',
  },
  {
    label: 'Server logs',
    path: '/logs',
    icon: Terminal,
    group: 'Server',
    description: 'The newest lines since the server started.',
  },
  {
    label: 'Problem reports',
    path: '/problem-reports',
    icon: FileWarning,
    group: 'Server',
    description:
      'Launcher logs sent when a game broke or with Report a problem. Players quote the ID on GitHub.',
  },
  {
    label: 'Audit log',
    path: '/audit',
    icon: ListChecks,
    group: 'Server',
    description: 'Who changed what, and when.',
  },
  {
    label: 'Settings',
    path: '/settings',
    icon: Settings2,
    group: 'Server',
    description: 'How the server runs, and how this dashboard looks.',
  },
]
