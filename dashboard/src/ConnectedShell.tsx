import { useEffect, useState } from 'react'
import type { ReactNode } from 'react'
import { NavLink, useLocation } from 'react-router-dom'
import { useQueryClient } from '@tanstack/react-query'
import { LogOut, Menu, ShieldCheck } from 'lucide-react'
import { Badge, Button, Modal } from './components/ui'
import { useGetServerStatus, useSignOutStaff } from './api/generated/http/client'
import type { StaffSession } from './api/generated/http/models'
import { ApiHttpError, setCsrfToken } from './api/transport'
import { dashboardCommit } from './build'
import { ThemeToggle } from './ThemeControls'
import { navigation } from './navigation'
const connectedPages = Object.fromEntries(navigation.map(({ path, label }) => [path, label]))
function Navigation({ onNavigate }: { onNavigate?: () => void }) {
  return (
    <nav aria-label="Main navigation">
      {['', 'Players', 'Duels & events', 'Server'].map((group) => (
        <div className="nav-group" key={group}>
          {group && <p className="nav-caption">{group}</p>}
          {navigation
            .filter((item) => item.group === group)
            .map(({ label, path, icon: Icon }) => (
              <NavLink
                key={path}
                to={path}
                end={path === '/'}
                onClick={onNavigate}
                className={({ isActive }) => `nav-link ${isActive ? 'active' : ''}`}
              >
                <Icon size={18} strokeWidth={1.8} />
                <span>{label}</span>
              </NavLink>
            ))}
        </div>
      ))}
    </nav>
  )
}
export function ConnectedShell({
  session,
  children,
}: {
  session: StaffSession
  children: ReactNode
}) {
  const client = useQueryClient()
  const status = useGetServerStatus({ query: { refetchInterval: 10000 } })
  const [menu, setMenu] = useState(false)
  const { pathname } = useLocation()
  const current = pathname.startsWith('/accounts/')
    ? 'Account details'
    : (connectedPages[pathname] ?? 'Page not found')
  const signOut = useSignOutStaff({
    mutation: {
      onSuccess: () => {
        setCsrfToken(undefined)
        void client.resetQueries()
      },
    },
  })
  useEffect(() => {
    document.title = `${current} · YO3 Revival`
    window.scrollTo({ top: 0, left: 0, behavior: 'instant' })
    if (!document.querySelector('[role="dialog"]'))
      document.getElementById('main')?.focus({ preventScroll: true })
  }, [current, pathname])
  return (
    <div className="app-shell">
      <a className="skip-link" href="#main">
        Skip to content
      </a>
      <aside className="sidebar">
        <NavLink to="/" aria-label="YO3 Revival home" className="brand">
          <img src="/revival-mark.png" width="43" height="43" alt="" />
          <div>
            <strong>
              YO3 <span>REVIVAL</span>
            </strong>
            <small>SERVER DASHBOARD</small>
          </div>
        </NavLink>
        <div className="workspace-card">
          <div>
            <strong>Your server</strong>
            <span>
              {status.error
                ? 'Connection interrupted'
                : status.data
                  ? `${status.data.online} ${status.data.online === 1 ? 'player' : 'players'} online`
                  : 'Checking connection…'}
            </span>
          </div>
          <Badge dot tone={status.error ? 'amber' : status.data ? 'green' : 'neutral'}>
            {status.error ? 'Offline' : status.data ? 'Online' : 'Checking'}
          </Badge>
        </div>
        <Navigation />
        <div className="sidebar-bottom">
          <div className="profile">
            <ShieldCheck size={20} />
            <div>
              <strong>{session.user}</strong>
              <span>
                {session.owner
                  ? 'This PC’s server'
                  : session.role === 'admin'
                    ? 'Administrator'
                    : 'Moderator'}
              </span>
            </div>
          </div>
        </div>
      </aside>
      <div className="main-shell">
        <header className="topbar">
          <div className="breadcrumbs">
            <Button
              variant="ghost"
              className="mobile-menu icon-button"
              aria-label="Open navigation"
              onClick={() => setMenu(true)}
            >
              <Menu size={20} />
            </Button>
            <span>Server</span>
            <span aria-hidden="true">/</span>
            <strong>{current}</strong>
          </div>
          <div className="topbar-right">
            <ThemeToggle />
            <Button
              onClick={() =>
                signOut.mutate({ headers: { 'Idempotency-Key': crypto.randomUUID() } })
              }
              disabled={signOut.isPending}
            >
              <LogOut size={16} />
              {signOut.isPending ? 'Signing out…' : 'Sign out'}
            </Button>
          </div>
        </header>
        <main id="main" className="main-content" tabIndex={-1}>
          {signOut.error && (
            <p role="alert" className="connected-error">
              {signOut.error instanceof ApiHttpError
                ? signOut.error.message
                : 'Could not sign out. Check the connection and try again.'}
            </p>
          )}
          {children}
          <footer className="page-footer">
            <span>
              YO3 Revival ·{' '}
              <a href="https://github.com/usersina/yo3-revival" target="_blank" rel="noreferrer">
                Project on GitHub
              </a>
            </span>
            <span>
              {status.data
                ? `Server v${status.data.version.replace(/^v/, '')}`
                : 'Server version unavailable'}
              {' · '}Dashboard {dashboardCommit.slice(0, 7)}
            </span>
          </footer>
        </main>
      </div>
      <Modal
        open={menu}
        onOpenChange={setMenu}
        title="Navigation"
        description="Every page of your server."
      >
        <div className="mobile-nav">
          <Navigation onNavigate={() => setMenu(false)} />
        </div>
      </Modal>
    </div>
  )
}
